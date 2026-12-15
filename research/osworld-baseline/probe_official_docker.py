"""Test official local Docker provider initialization, not guest boot or scoring."""
import os
# Pin the probe to the local socket; do not fall back to a remote Docker service.
os.environ['DOCKER_HOST']='unix:///var/run/docker.sock'
from desktop_env.providers import create_vm_manager_and_provider
mgr,provider=create_vm_manager_and_provider('docker',None)
assert provider.client.ping()
print('official provider connected to a local Docker daemon; no guest started')
