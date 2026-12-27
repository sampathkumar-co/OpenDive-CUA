param([string]$Dir)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName PresentationFramework
[xml]$spec=[IO.File]::ReadAllText("$Dir/window.xml")
$win=[Windows.Markup.XamlReader]::Load((New-Object System.Xml.XmlNodeReader $spec))
function Record($sender) {
    $id=[Windows.Automation.AutomationProperties]::GetAutomationId($sender)
    [IO.File]::AppendAllText("$Dir/events","$id`n")
}
foreach($name in 'A','B'){
    $item=$win.FindName($name)
    if($item -is [Windows.Controls.TextBox]){
        $item.Add_TextChanged({Record $this})
    }elseif($item -is [Windows.Controls.ComboBox]){
        $item.Add_DropDownOpened({Record $this})
    }else{
        if($name -eq 'A'){
            $item.Parent.Add_SelectionChanged({
                if($this.SelectedItem.Name -in 'A','B'){Record $this.SelectedItem}
            })
        }
    }
}
[void]$win.ShowDialog()
