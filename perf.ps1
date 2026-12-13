# Perf sampler for the perf budget in the plan. Run while the app sits in a target
# scenario (idle / playing / animating), then read the numbers against the budget.
param(
  [string]$Name = "fastube",
  [int]$Seconds = 10
)
$ErrorActionPreference = "Stop"
$proc = Get-Process -Name $Name -ErrorAction SilentlyContinue
if (-not $proc) { "process '$Name' not found"; exit 1 }
$cores = [Environment]::ProcessorCount
$cpuPath = "\Process($Name*)\% Processor Time"
$cpu = (Get-Counter $cpuPath -SampleInterval 1 -MaxSamples $Seconds -ErrorAction Stop).CounterSamples |
  Where-Object { $_.InstanceName -like "$Name*" } |
  ForEach-Object { $_.CookedValue }
$cpuCoreAvg = ($cpu | Measure-Object -Average).Average
$cpuCoreMax = ($cpu | Measure-Object -Maximum).Maximum
$proc.Refresh()
[pscustomobject]@{
  Process        = $Name
  Samples        = $Seconds
  CpuPctOneCore  = [math]::Round($cpuCoreAvg, 2)
  CpuPctMachine  = [math]::Round($cpuCoreAvg / $cores * 100, 2)
  CpuPeakMachine = [math]::Round($cpuCoreMax / $cores * 100, 2)
  RamMb          = [math]::Round($proc.WorkingSet64 / 1MB, 1)
  PrivateMb      = [math]::Round($proc.PrivateMemorySize64 / 1MB, 1)
} | Format-List
"Presents/frame timing: use PresentMon or Task Manager 'GPU' column alongside this."
