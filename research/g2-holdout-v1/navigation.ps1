# Disposable WPF navigation test. No system settings or external commands.
param([string]$Proof)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName PresentationFramework
[xml]$spec=@'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
 xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml" Title="OpenDive navigation fixture" Width="500" Height="320">
 <DockPanel>
  <Menu DockPanel.Dock="Top">
   <MenuItem Header="Inspect" Name="Inspect" AutomationProperties.AutomationId="inspect-parent"><MenuItem Header="Information"/></MenuItem>
  </Menu>
  <TabControl>
   <TabItem Header="Start"><TextBlock Text="Start"/></TabItem>
   <TabItem Header="Details" Name="Details" AutomationProperties.AutomationId="details-tab">
    <StackPanel><ComboBox Name="Options" AutomationProperties.Name="Choices" AutomationProperties.AutomationId="choices">
     <ComboBoxItem>First</ComboBoxItem><ComboBoxItem>Second</ComboBoxItem>
    </ComboBox></StackPanel>
   </TabItem>
  </TabControl>
 </DockPanel>
</Window>
'@
$win=[Windows.Markup.XamlReader]::Load((New-Object System.Xml.XmlNodeReader $spec))
$details=$win.FindName('Details')
$combo=$win.FindName('Options')
$menu=$win.FindName('Inspect')
$combo.Add_DropDownOpened({if($details.IsSelected -and $combo.IsDropDownOpen){[IO.File]::AppendAllText($Proof,"details+choices`n")}})
$menu.Add_SubmenuOpened({if($menu.IsSubmenuOpen){[IO.File]::AppendAllText($Proof,"menu`n")}})
[void]$win.ShowDialog()
