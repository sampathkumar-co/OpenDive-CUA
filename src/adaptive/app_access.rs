//! Which programs Live may be let into for good. The user decides; this only says
//! for which ones that is never offered, and how a program is told apart.

/// A program as Windows identifies it.
#[derive(Clone,Debug,PartialEq,Eq)]
pub(super) struct App{
    /// Its package identity, or else the full path of its file.
    pub id:String,
    pub name:String,pub title:String,
    /// The title speaks of money, passwords or security.
    pub delicate:bool,
}

/// Programs that run other programs or commands, so that allowing one allows anything.
const COMMANDS:&[&str]=&["cmd","powershell","powershell_ise","pwsh","windowsterminal","wt","conhost","openconsole","wsl","wslhost","bash","sh","mintty","git-bash","putty","kitty","mobaxterm",
    "alacritty","wezterm-gui","hyper","tabby","python","pythonw","py","java","javaw","node","wscript","cscript","mshta","rundll32","mstsc","vmconnect"];
/// Programs that keep passwords.
const SECRETS:&[&str]=&["keepass","keepassxc","1password","bitwarden","lastpass","dashlane","nordpass","roboform","enpass","protonpass","keeper","keeperpasswordmanager","authenticator","authy","passwordsafe","pwsafe","buttercup","padloc","kleopatra","veracrypt"];
/// Programs that set up or protect the computer.
const SYSTEM:&[&str]=&["systemsettings","control","mmc","regedit","regedt32","msconfig","taskmgr","useraccountcontrolsettings","securityhealthui","securityhealthhost","sechealthui","consent","credentialuibroker","procexp","procexp64","gpedit","secpol"];
const DELICATE:&[&str]=&["bank","banking","netbanking","ebanking","password","passwords","passkey","passkeys","passcode","credential","credentials","wallet","paypal","payment","payments","checkout","upi","brokerage","trading","demat","keychain","vault","firewall","antivirus","defender"];

fn words(text:&str)->Vec<String>{text.split(|c:char|!c.is_alphanumeric()).filter(|word|!word.is_empty()).map(str::to_lowercase).collect()}
/// "SBI YONO", "HDFC Bank" and "mybank" all speak of a bank.
fn delicate(text:&str)->bool{words(text).iter().any(|word|DELICATE.contains(&word.as_str())||word.ends_with("bank")||word.ends_with("banking")||word.ends_with("wallet"))}

impl App{
    pub(super) fn new(package:Option<&str>,path:&str,title:&str)->Self{
        let file=path.rsplit(['\\','/']).next().unwrap_or(path);
        let stem=file.rsplit_once('.').map_or(file,|(stem,_)|stem);
        Self{id:package.map_or_else(||format!("file:{}",path.to_lowercase()),|id|format!("package:{id}")),name:stem.to_owned(),title:title.to_owned(),delicate:delicate(title)}
    }
    /// Whether "always" may be offered at all.
    pub(super) fn lasting(&self)->bool{
        let name=self.name.to_lowercase();
        let plain:String=name.chars().filter(|c|c.is_alphanumeric()||matches!(c,'_'|'-')).collect();
        let kept=words(&self.id);
        !self.delicate&&!delicate(&self.id)&&!delicate(&name)
            &&![COMMANDS,SECRETS,SYSTEM].iter().any(|list|list.contains(&plain.as_str())||list.iter().any(|known|known.len()>4&&kept.iter().any(|word|word==known)))
            &&!plain.starts_with("python")
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    fn app(package:Option<&str>,path:&str,title:&str)->App{App::new(package,path,title)}

    #[test]
    fn some_programs_are_never_allowed_for_good(){
        for (path,title) in [(r"c:\windows\system32\cmd.exe","Command Prompt"),(r"c:\program files\powershell\7\pwsh.exe","x"),(r"c:\x\keepassxc.exe","Database"),
            (r"c:\windows\immersivecontrolpanel\systemsettings.exe","Settings"),(r"c:\windows\regedit.exe","Registry Editor"),(r"c:\python313\pythonw.exe","OpenDive"),
            (r"c:\program files\google\chrome\application\chrome.exe","HDFC Bank NetBanking - Google Chrome"),(r"c:\apps\mybank\client.exe","Home")]{
            assert!(!app(None,path,title).lasting(),"{path}");
        }
        assert!(!app(Some("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"),r"c:\program files\windowsapps\x\windowsterminal.exe","t").lasting());
        assert!(!app(Some("Microsoft.SecHealthUI_8wekyb3d8bbwe!SecHealthUI"),r"c:\x\sechealthui.exe","Windows Security").lasting());
        for (path,title) in [(r"c:\windows\explorer.exe","Reports - File Explorer"),(r"c:\program files\google\chrome\application\chrome.exe","News - Google Chrome"),(r"c:\x\notepad.exe","note.txt")]{
            assert!(app(None,path,title).lasting(),"{path}");
        }
    }

    #[test]
    fn programs_with_one_file_name_stay_apart(){
        assert_ne!(app(None,r"c:\a\notes.exe","").id,app(None,r"c:\b\notes.exe","").id);
        assert_eq!(app(None,r"C:\A\Notes.exe","one").id,app(None,r"c:\a\notes.exe","two").id);
        assert_ne!(app(Some("x"),r"c:\a\notes.exe","").id,app(None,"x","").id);
    }
}
