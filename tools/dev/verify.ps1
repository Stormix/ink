# Disposable captures. Steps go in a text file, described in .agents/skills/verify-ink/SKILL.md.
if ($args.Where({ $_ -is [scriptblock] })) { throw "Write the steps in a file and pass its path. See .agents/skills/verify-ink/SKILL.md." }
& "$PSScriptRoot/../inkdev/run.ps1" verify @args
exit $LASTEXITCODE
