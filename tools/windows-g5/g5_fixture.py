"""Disposable GitHub Windows runner fixture provisioning, not product code."""
import csv
import ctypes
from ctypes import wintypes
import json
import os
from pathlib import Path
import re
import shutil
import subprocess


def require_ci():
    if os.name != 'nt' or os.environ.get('GITHUB_ACTIONS') != 'true' or os.environ.get('OPENDIVE_DISPOSABLE_WINDOWS_G5') != '1':
        raise RuntimeError('Explicit disposable Windows CI authorization required')


def icacls(path, *args):
    subprocess.run(['icacls.exe',str(path),*args],check=True,capture_output=True,timeout=15)


def grant(path,sid,rights):
    if not re.fullmatch(r'S-1-(?:\d+-)*\d+',sid):
        raise ValueError('invalid SID')
    icacls(path,'/grant','*'+sid+':'+rights)


class Fixture:
    def __init__(self,root,workspace,source):
        require_ci()
        self.root=Path(root).resolve()
        self.workspace=Path(workspace).resolve()
        runner=Path(os.environ['RUNNER_TEMP']).resolve()
        if not self.root.is_relative_to(runner) or self.root==runner or self.workspace.parent!=self.root:
            raise ValueError('fixture must be confined to disposable runner temp directory')
        self.profile=None
        self.userenv=ctypes.WinDLL('userenv',use_last_error=True)
        self.advapi=ctypes.WinDLL('advapi32',use_last_error=True)
        self.userenv.CreateAppContainerProfile.argtypes=[wintypes.LPCWSTR,wintypes.LPCWSTR,wintypes.LPCWSTR,ctypes.c_void_p,wintypes.DWORD,ctypes.POINTER(ctypes.c_void_p)]
        self.userenv.CreateAppContainerProfile.restype=ctypes.c_long
        self.userenv.DeleteAppContainerProfile.argtypes=[wintypes.LPCWSTR]
        self.userenv.DeleteAppContainerProfile.restype=ctypes.c_long
        self.advapi.FreeSid.argtypes=[ctypes.c_void_p]
        self.advapi.FreeSid.restype=ctypes.c_void_p
        # Source binary is never modified. The test copy is removed with the fixture.
        bin_dir=self.root/'bin'
        bin_dir.mkdir()
        self.exe=bin_dir/'probe.exe'
        shutil.copy2(source,self.exe)
        # Restricted worker disables admin privileges. Explicit read rights for
        # the actual runner identity on newly-created fixture paths only.
        user_output=subprocess.check_output(['whoami.exe','/user','/fo','csv','/nh'],text=True)
        user_sid=list(csv.reader(user_output.splitlines()))[0][1].strip()
        grant(self.root,user_sid,'RX')
        grant(self.workspace,user_sid,'(OI)(CI)RX')
        grant(self.workspace/'notes.txt',user_sid,'RX')
        print('G5_FIXTURE_ACL scope=disposable_workspace current_user_read=true',flush=True)

    def provision_read(self):
        if self.profile is not None: return
        data=json.loads(subprocess.check_output([str(self.exe),'isolation-profile',str(self.workspace)],text=True,timeout=15))
        name,sid=data['read']['name'],data['read']['sid']
        pointer=ctypes.c_void_p()
        hr=self.userenv.CreateAppContainerProfile(name,'OpenDive G5 disposable fixture','Read-only G5 CI',None,0,ctypes.byref(pointer))
        if hr!=0: raise RuntimeError('CreateAppContainerProfile HRESULT '+hex(hr & 0xffffffff))
        self.profile=name
        if pointer: self.advapi.FreeSid(pointer)
        else: raise RuntimeError('profile returned no SID')
        # Follow the existing G1 fixture's explicit, narrow read grants.
        grant(self.root,sid,'RX')
        grant(self.exe.parent,sid,'(OI)(CI)RX')
        grant(self.exe,sid,'RX')
        grant(self.workspace,sid,'(OI)(CI)RX')
        icacls(self.workspace,'/setintegritylevel','(OI)(CI)L','/T')
        print('G5_FIXTURE_PROFILE provisioned_read_only=true capabilities=0',flush=True)

    def close(self):
        if self.profile is not None:
            hr=self.userenv.DeleteAppContainerProfile(self.profile)
            if hr!=0: raise RuntimeError('DeleteAppContainerProfile HRESULT '+hex(hr & 0xffffffff))
            self.profile=None
            print('G5_FIXTURE_PROFILE cleanup=true',flush=True)
