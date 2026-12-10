pub const SUPPORTED_SHELLS:[&str;4]=["bash","zsh","fish","powershell"];
pub fn normalize_shell(shell:&str)->Option<&'static str>{
    let n=shell.trim().to_lowercase();
    match n.as_str(){ "pwsh"=>Some("powershell"), "bash"=>Some("bash"), "zsh"=>Some("zsh"), "fish"=>Some("fish"), "powershell"=>Some("powershell"), _=>None }
}
pub fn generate_completion(shell:&str)->Result<String,String>{
    let norm=normalize_shell(shell).ok_or_else(||format!("Unsupported shell '{}'. Supported: bash, zsh, fish, powershell.",shell))?;
    Ok(match norm{ "bash"=>bash(), "zsh"=>zsh(), "fish"=>fish(), _=>powershell() })
}
fn bash()->String{ r#"# bash completion for open-nami
_open_nami_completions() {
    local cur prev
    cur="${COMP_WORDS[COMP_CWORD]}"
    prev="${COMP_WORDS[COMP_CWORD-1]}"
    local options="--help -h --version -v --doctor --output -o --watch -w --batch -b --update -U --update-ytdlp --update-gallerydl --theme --photos --videos --stories --highlights --all --since --until --limit -l --resume --write-metadata --no-track --platform -p --completion"
    local subcommands="pull sync list track untrack"
    case "$prev" in
        --theme) COMPREPLY=($(compgen -W "auto light dark" -- "$cur")); return 0 ;;
        --completion) COMPREPLY=($(compgen -W "bash zsh fish powershell" -- "$cur")); return 0 ;;
        -p|--platform) COMPREPLY=($(compgen -W "instagram tiktok facebook x" -- "$cur")); return 0 ;;
        -o|--output) COMPREPLY=($(compgen -d -- "$cur")); return 0 ;;
        -b|--batch) COMPREPLY=($(compgen -f -- "$cur")); return 0 ;;
        --since|--until|-l|--limit|--early-exit) return 0 ;;
    esac
    if [[ "$cur" == -* ]]; then COMPREPLY=($(compgen -W "$options" -- "$cur")); return 0;
    elif [[ "$COMP_CWORD" -eq 1 ]]; then COMPREPLY=($(compgen -W "$subcommands" -- "$cur")); return 0; fi
}
complete -F _open_nami_completions open-nami
complete -F _open_nami_completions opennami
complete -F _open_nami_completions nami
complete -F _open_nami_completions on
"#.to_string() }
fn zsh()->String{ r#"#compdef open-nami opennami nami on
_open_nami() {
    _arguments -s -S \
        '(-h --help)'{-h,--help}'[Show help message]' \
        '(-v --version)'{-v,--version}'[Show version number]' \
        '--doctor[Run environment and dependency diagnostics]' \
        '(-o --output)'{-o,--output}'[Set custom output directory]:output directory:_files -/' \
        '(-w --watch)'{-w,--watch}'[Watch clipboard for profile links and auto-download]' \
        '(-b --batch)'{-b,--batch}'[Download multiple profiles from a batch file]:batch file:_files' \
        '(-U --update)'{-U,--update}'[Update bundled engines]' \
        '--update-ytdlp[Update only bundled yt-dlp binary]' \
        '--update-gallerydl[Update only bundled gallery-dl binary]' \
        '--theme[Set color theme]:theme:(auto light dark)' \
        '--photos[Download photos only]' \
        '--videos[Download videos and reels only]' \
        '--stories[Download stories only (Instagram)]' \
        '--highlights[Download highlights only (Instagram)]' \
        '--all[Download all available media]' \
        '--since[Filter posts on or after date]:date:' \
        '--until[Filter posts on or before date]:date:' \
        '(-l --limit)'{-l,--limit}'[Limit maximum items to download]:limit:' \
        '--resume[Resume download from saved pagination checkpoint]' \
        '--write-metadata[Save post metadata and captions to sidecar .json files]' \
        '--no-track[Do not add downloaded profile to tracked history registry]' \
        '(-p --platform)'{-p,--platform}'[Specify platform]:platform:(instagram tiktok facebook x)' \
        '--completion[Generate shell completion script]:shell:(bash zsh fish powershell)' \
        '--early-exit[Pull early-exit threshold]:n:' \
        '1:subcommand:(pull sync list track untrack)'
}
compdef _open_nami open-nami opennami nami on
"#.to_string() }
fn fish()->String{ r#"# fish completion for open-nami
complete -c open-nami -f
complete -c open-nami -s h -l help -d "Show help message"
complete -c open-nami -s v -l version -d "Show version number"
complete -c open-nami -l doctor -d "Run environment and dependency diagnostics"
complete -c open-nami -s o -l output -r -a "(__fish_complete_directories)" -d "Set custom output directory"
complete -c open-nami -s w -l watch -d "Watch clipboard for profile links and auto-download"
complete -c open-nami -s b -l batch -r -F -d "Download multiple profiles from a batch file"
complete -c open-nami -s U -l update -d "Update bundled engines"
complete -c open-nami -l update-ytdlp -d "Update only bundled yt-dlp binary"
complete -c open-nami -l update-gallerydl -d "Update only bundled gallery-dl binary"
complete -c open-nami -l theme -x -a "auto light dark" -d "Set color theme"
complete -c open-nami -l photos -d "Download photos only"
complete -c open-nami -l videos -d "Download videos and reels only"
complete -c open-nami -l stories -d "Download stories only (Instagram)"
complete -c open-nami -l highlights -d "Download highlights only (Instagram)"
complete -c open-nami -l all -d "Download all available media"
complete -c open-nami -l since -x -d "Filter posts on or after date"
complete -c open-nami -l until -x -d "Filter posts on or before date"
complete -c open-nami -s l -l limit -x -d "Limit maximum items to download"
complete -c open-nami -l resume -d "Resume download from saved pagination checkpoint"
complete -c open-nami -l write-metadata -d "Save post metadata and captions to sidecar .json files"
complete -c open-nami -l no-track -d "Do not add downloaded profile to tracked history registry"
complete -c open-nami -s p -l platform -x -a "instagram tiktok facebook x" -d "Specify platform"
complete -c open-nami -l completion -x -a "bash zsh fish powershell" -d "Generate shell completion script"
complete -c open-nami -l early-exit -x -d "Pull early-exit threshold"
complete -c open-nami -n "__fish_use_subcommand" -a "pull sync list track untrack" -d "Subcommand"
for cmd in opennami nami on
    complete -c $cmd -w open-nami
end
"#.to_string() }
fn powershell()->String{ r#"# PowerShell completion for open-nami
$completer = {
    param($wordToComplete, $commandAst, $cursorPosition)
    $elements = $commandAst.CommandElements
    $lastWord = if ($elements.Count -gt 0) { $elements[-1].Extent.Text } else { '' }
    $secondLastWord = if ($elements.Count -gt 1) { $elements[-2].Extent.Text } else { '' }
    $prev = if ([string]::IsNullOrEmpty($wordToComplete)) { $lastWord } else { $secondLastWord }
    if ($prev -eq '--theme') { $themes = @('auto','light','dark'); $themes | Where-Object { $_ -like "$wordToComplete*" } | ForEach-Object { [System.Management.Automation.CompletionResult]::new($_, $_, 'ParameterValue', "Theme: $_") }; return }
    if ($prev -eq '--completion') { $shells = @('bash','zsh','fish','powershell'); $shells | Where-Object { $_ -like "$wordToComplete*" } | ForEach-Object { [System.Management.Automation.CompletionResult]::new($_, $_, 'ParameterValue', "Shell: $_") }; return }
    if ($prev -eq '-p' -or $prev -eq '--platform') { $platforms = @('instagram','tiktok','facebook','x'); $platforms | Where-Object { $_ -like "$wordToComplete*" } | ForEach-Object { [System.Management.Automation.CompletionResult]::new($_, $_, 'ParameterValue', "Platform: $_") }; return }
    if ($prev -in @('-o','--output','-b','--batch','--since','--until','-l','--limit','--early-exit')) { return }
    if ($wordToComplete -like '-*') {
        $options = @('--help','--version','--doctor','--output','--watch','--batch','--update','--update-ytdlp','--update-gallerydl','--theme','--photos','--videos','--stories','--highlights','--all','--since','--until','--limit','--resume','--write-metadata','--no-track','--platform','--completion','--early-exit')
        $options | Where-Object { $_ -like "$wordToComplete*" } | ForEach-Object { [System.Management.Automation.CompletionResult]::new($_, $_, 'ParameterValue', $_) }
        return
    }
    @('pull','sync','list','track','untrack') | Where-Object { $_ -like "$wordToComplete*" } | ForEach-Object { [System.Management.Automation.CompletionResult]::new($_, $_, 'ParameterValue', $_) }
}
Register-ArgumentCompleter -CommandName open-nami,opennami,nami,on -ScriptBlock $completer
"#.to_string() }
#[cfg(test)] mod tests{ use super::*; #[test] fn shells(){ for s in ["bash","zsh","fish","powershell","pwsh"]{ let out=generate_completion(s).unwrap(); assert!(out.contains("pull")); assert!(out.contains("--doctor")||out.contains("doctor")); } assert!(generate_completion("tcsh").is_err()); } }