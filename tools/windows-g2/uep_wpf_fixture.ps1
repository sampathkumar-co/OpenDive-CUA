# Disposable WPF provider fixture. No user data, persistence or commands from UI.
param([Parameter(Mandatory=$true)][string]$Oracle,[switch]$Virtual)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName PresentationFramework
Add-Type -AssemblyName PresentationCore
Add-Type -AssemblyName WindowsBase
Add-Type -AssemblyName System.Data
[xml]$xaml=@'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
 xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml"
 Title="UEP WPF provider fixture" Width="720" Height="540" WindowStartupLocation="CenterScreen">
 <Grid Margin="16">
  <Grid.RowDefinitions><RowDefinition Height="150"/><RowDefinition Height="*"/></Grid.RowDefinitions>
  <TextBox Name="Document" AutomationProperties.AutomationId="uep-document" AutomationProperties.Name="Document content"
     AcceptsReturn="True" TextWrapping="Wrap" VerticalScrollBarVisibility="Auto" />
  <DataGrid Name="Data" Grid.Row="1" Margin="0,12,0,0" AutomationProperties.AutomationId="uep-grid" AutomationProperties.Name="Data report"
     AutoGenerateColumns="True" CanUserAddRows="False" IsReadOnly="True" EnableRowVirtualization="False" EnableColumnVirtualization="False" />
 </Grid>
</Window>
'@
$reader=New-Object System.Xml.XmlNodeReader $xaml
$window=[Windows.Markup.XamlReader]::Load($reader)
$document=$window.FindName('Document')
$grid=$window.FindName('Data')
$document.Text=('Native provider text | ' * 120)
$table=New-Object System.Data.DataTable
[void]$table.Columns.Add('Item',[string])
[void]$table.Columns.Add('Count',[int])
[void]$table.Columns.Add('Status',[string])
$last=4
if($Virtual){
 $grid.EnableRowVirtualization=$true
 $last=199
}
foreach($i in 0..$last){
 $row=$table.NewRow()
 $row.Item('Item')="Record $i"
 $row.Item('Count')=$i+10
 $row.Item('Status')='Ready'
 $table.Rows.Add($row)
}
$grid.ItemsSource=$table.DefaultView
$window.Add_ContentRendered({
 $grid.UpdateLayout()
 # Read actual application object state; no accessibility API involved.
 $cells=@();foreach($item in $grid.Items){$cells+=,@([string]$item.Item,[string]$item.Count,[string]$item.Status)}
 $virtualOffscreen=($Virtual -and $null -eq $grid.ItemContainerGenerator.ContainerFromIndex($last))
 $state=@{virtualOffscreen=$virtualOffscreen;text=$document.Text;rows=$grid.Items.Count;columns=$grid.Columns.Count;cells=$cells}
 [System.IO.File]::WriteAllText($Oracle,($state | ConvertTo-Json -Compress),[System.Text.UTF8Encoding]::new($false))
})
[void]$window.ShowDialog()
