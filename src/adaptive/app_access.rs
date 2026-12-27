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
    /// The kind of its window.
    class:String,
}

/// Programs that run other programs or commands, so that allowing one allows anything.
const COMMANDS:&[&str]=&["cmd","powershell","powershell_ise","pwsh","windowsterminal","wt","conhost","openconsole","wsl","wslhost","ssh","sftp","ftp","telnet","bash","sh","mintty","git-bash","putty","kitty","mobaxterm",
    "alacritty","wezterm-gui","hyper","tabby","python","pythonw","py","java","javaw","node","deno","bun","perl","ruby","php","autohotkey","autohotkey64","autohotkey32","autoit3","code","devenv","idea64","pycharm64","wscript","cscript","mshta","rundll32","mstsc","vmconnect","anydesk","teamviewer","rustdesk","vncviewer","conemu","conemu64","conemuc","cmder","git-cmd","plink","cursor","windsurf","vscodium","sublime_text","runas","jupyter","aeroadmin","totalcmd64","warp"];
/// Programs that keep passwords.
const SECRETS:&[&str]=&["keepass","keepassxc","1password","bitwarden","lastpass","dashlane","nordpass","roboform","enpass","protonpass","keeper","keeperpasswordmanager","authenticator","authy","passwordsafe","keepass2","credwiz","strongbox","pwsafe","buttercup","padloc","kleopatra","veracrypt","winauth","gopass","safeincloud"];
/// Programs that set up or protect the computer.
const SYSTEM:&[&str]=&["systemsettings","control","mmc","regedit","regedt32","msconfig","taskmgr","useraccountcontrolsettings","securityhealthui","securityhealthhost","sechealthui","consent","credentialuibroker","procexp","procexp64","gpedit","secpol","msiexec","setup","installer","netplwiz","optionalfeatures","rstrui","diskpart","diskmgmt","eventvwr","services","sysdm","bcdedit","bcdboot","taskschd","perfmon","resmon","dism","wusa","cleanmgr","dfrgui","sdclt","uninstall","uninstaller","systemproperties","systempropertiesadvanced","systempropertiesprotection","systempropertiesremote","systempropertieshardware","systempropertiesperformance","systempropertiescomputername"];
/// Pages of the Control Panel show only their own name.
const PANELS:&[&str]=&["power options","programs and features","default programs","user accounts","network connections","network and sharing center","credential manager","administrative tools","windows tools","windows defender firewall","indexing options","autoplay","backup and restore","bitlocker drive encryption","file history","recovery","sync center","troubleshooting","devices and printers","color management","ease of access center","storage spaces","region","sound","system","security and maintenance","work folders","internet options","device manager"];
const DELICATE:&[&str]=&["bank","banking","netbanking","ebanking","password","passwords","passkey","passkeys","passcode","credential","credentials","wallet","paypal","payment","payments","pay","checkout","upi","yono","phonepe","paytm","gpay","bhim","zerodha","groww","upstox","onlinesbi","hsbc","icici","hdfc","razorpay","kreditkarte","keepass","keepassxc","1password","imobile","netbank","sparkasse","revolut","venmo","cashapp","zelle","coinbase","binance","banks","wallets","passwort","passwörter","contraseña","contraseñas","bankieren","banque","banco","banca","बैंक","బ్యాంక్","బ్యాంకు","పాస్వర్డ్","brokerage","trading","demat","keychain","vault","firewall","antivirus","defender"];

/// Letters of other alphabets that look like Latin ones, so that "Bаnk" is still a bank.
fn latin(text:&str)->String{
    let mixed=text.chars().any(|c|c.is_ascii_alphabetic());
    text.chars().filter(|c|!matches!(c,'\u{200b}'..='\u{200d}'|'\u{ad}'|'\u{2060}'|'\u{feff}')||!mixed&&matches!(c,'\u{200c}'|'\u{200d}')).map(|c|if !mixed{c}else{match c{
        'а'|'А'|'α'|'Α'=>'a','е'|'Е'|'ε'|'Ε'=>'e','о'|'О'|'ο'|'Ο'=>'o','р'|'Р'|'ρ'|'Ρ'=>'p','с'|'С'=>'c','у'|'У'|'Υ'=>'y','х'|'Х'|'Χ'=>'x','і'|'І'|'ι'|'Ι'=>'i','к'|'К'|'κ'|'Κ'=>'k','В'|'Β'=>'b','Н'|'Η'=>'h','М'|'Μ'=>'m','Т'|'Τ'=>'t','Ν'=>'n',
        'Ａ'..='Ｚ'|'ａ'..='ｚ'=>char::from_u32(c as u32-0xfee0).unwrap_or(c),_=>c}}).collect()
}
/// Combining signs belong to their word in Indian scripts.
fn words(text:&str)->Vec<String>{latin(text).split(|c:char|!c.is_alphanumeric()&&!matches!(c,'\u{900}'..='\u{dff}')).filter(|word|!word.is_empty()).map(str::to_lowercase).collect()}
/// "SBI YONO", "HDFC Bank" and "mybank" all speak of a bank.
fn delicate(text:&str)->bool{words(text).iter().any(|word|DELICATE.contains(&word.as_str())||word.ends_with("bank")||word.ends_with("banking")||word.ends_with("wallet"))||{let text=words(text).join(" ");["enter pin","credit card","debit card","card number","sign in to your account","control panel"].iter().any(|known|text.contains(known))}}

impl App{
    pub(super) fn new(package:Option<&str>,path:&str,title:&str,class:&str)->Self{
        let file=path.rsplit(['\\','/']).next().unwrap_or(path);
        let stem=file.rsplit_once('.').map_or(file,|(stem,_)|stem);
        Self{id:package.map_or_else(||format!("file:{}",path.to_lowercase()),|id|format!("package:{id}")),name:stem.to_owned(),title:title.to_owned(),delicate:delicate(title),class:class.to_owned()}
    }
    /// Whether it sets up the computer itself. A change there always asks.
    pub(super) fn system(&self)->bool{
        let name=self.name.to_lowercase();
        SYSTEM.contains(&name.as_str())||name=="rundll32"||self.id.starts_with("package:")&&words(&self.id).iter().any(|word|word=="sechealthui")
            ||name=="explorer"&&words(&self.title).join(" ").contains("control panel")||name=="explorer"&&{let title=words(self.title.trim_end_matches(" - File Explorer")).join(" ");PANELS.iter().any(|page|title==*page||title.starts_with("backup and restore"))}||name.starts_with("unins")&&name[5..].chars().all(|c|c.is_ascii_digit())
    }
    /// An ordinary program, or the settings of Windows. The yes at the start covers it. Programs
    /// for money, passwords and commands, and those that install or protect, are asked for.
    pub(super) fn everyday(&self)->bool{
        self.lasting()||!self.delicate&&self.name.eq_ignore_ascii_case("systemsettings")
    }
    /// Whether "always" may be offered at all.
    pub(super) fn lasting(&self)->bool{
        let name=self.name.to_lowercase();
        let plain:String=name.chars().filter(|c|c.is_alphanumeric()||matches!(c,'_'|'-')).collect();
        let kept=words(&self.id);
        !self.system()&&!self.delicate&&!delicate(&self.id)&&!delicate(&name)
            &&![COMMANDS,SECRETS,SYSTEM].iter().any(|list|list.contains(&plain.as_str())||list.iter().any(|known|known.len()>4&&kept.iter().any(|word|word==known)))
            // A command window stays one under any other file name. A short path hides the real name.
            &&!matches!(self.class.as_str(),"ConsoleWindowClass"|"PseudoConsoleWindow"|"CASCADIA_HOSTING_WINDOW_CLASS")&&!self.id.contains('~')
            &&!plain.starts_with("python")&&!plain.starts_with("autohotkey")
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    fn app(package:Option<&str>,path:&str,title:&str)->App{App::new(package,path,title,"")}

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
    fn banks_command_windows_and_settings_are_known_in_other_words(){
        for title in ["SBI YONO","PhonePe","Google Pay","B\u{430}nk of India","Your wallets","Pay by credit card","స్టేట్ బ్యాంక్","Passwort-Manager"]{assert!(!app(None,r"c:\x\viewer.exe",title).lasting(),"{title}");}
        for title in ["Payroll notes","Banknote collection","Riverbed","Пояснение"]{assert!(app(None,r"c:\x\viewer.exe",title).lasting(),"{title}");}
        assert!(!App::new(None,r"c:\x\tool.exe","x","ConsoleWindowClass").lasting());
        assert!(!app(None,r"c:\x\keepas~1.exe","Database").lasting());
        for (path,title) in [(r"c:\windows\explorer.exe","Control Panel\\System and Security"),(r"c:\windows\system32\regedt32.exe","x"),(r"c:\windows\system32\mmc.exe","x")]{let app=app(None,path,title);assert!(app.system()&&!app.lasting(),"{path}");}
        assert!(!app(None,r"c:\windows\explorer.exe","Reports").system());
    }
    #[test]
    fn one_yes_covers_ordinary_programs_and_no_others(){
        for (path,title) in [(r"c:\x\notepad.exe","note.txt"),(r"c:\windows\immersivecontrolpanel\systemsettings.exe","Settings"),(r"c:\x\mspaint.exe","Untitled - Paint")]{assert!(app(None,path,title).everyday(),"{path}");}
        for (path,title) in [(r"c:\windows\system32\cmd.exe","Command Prompt"),(r"c:\x\keepassxc.exe","Database"),(r"c:\windows\regedit.exe","Registry Editor"),(r"c:\x\chrome.exe","HDFC Bank NetBanking"),(r"c:\x\setup.exe","Setup")]{assert!(!app(None,path,title).everyday(),"{path}");}
    }
    #[test]
    fn programs_with_one_file_name_stay_apart(){
        assert_ne!(app(None,r"c:\a\notes.exe","").id,app(None,r"c:\b\notes.exe","").id);
        assert_eq!(app(None,r"C:\A\Notes.exe","one").id,app(None,r"c:\a\notes.exe","two").id);
        assert_ne!(app(Some("x"),r"c:\a\notes.exe","").id,app(None,"x","").id);
    }
}
