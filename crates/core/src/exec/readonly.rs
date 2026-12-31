//! Recognize a small command language. Never pass matched input to a shell.
use super::*;

pub(super) enum Query {
    System(&'static str),
    #[cfg(windows)]
    Local {
        path: PathBuf,
        handles: Vec<std::fs::File>,
        list: bool,
    },
}

impl AgentTerminal {
    pub fn select_readonly(&mut self, request: &str) -> bool {
        self.readonly = Query::parse(&self.command, request, &self.attachments);
        self.readonly.is_some()
    }
}

impl Query {
    fn parse(command: &str, request: &str, files: &[PathBuf]) -> Option<Self> {
        if !cfg!(windows) || command.chars().any(char::is_control) {
            return None;
        }
        let command = command.trim();
        let script = match command.to_ascii_lowercase().as_str() {
            "get-date" => "[DateTime]::Now.ToString('o')",
            "[environment]::osversion.versionstring" => "[Environment]::OSVersion.VersionString",
            "get-psdrive -psprovider filesystem" => "foreach($d in [IO.DriveInfo]::GetDrives()){if($d.DriveType -eq 'Fixed' -and $d.IsReady){'{0} FreeBytes={1} TotalBytes={2}' -f $d.Name,$d.AvailableFreeSpace,$d.TotalSize}}",
            "get-process" => "foreach($p in [Diagnostics.Process]::GetProcesses()){'{0} {1}' -f $p.Id,$p.ProcessName}",
            "ipconfig" | "get-netipaddress" => "foreach($a in [Net.NetworkInformation.NetworkInterface]::GetAllNetworkInterfaces()){foreach($ip in $a.GetIPProperties().UnicastAddresses){'{0} {1}' -f $a.Name,$ip.Address}}",
            _ => return Self::local(command, request, files),
        };
        Some(Self::System(script))
    }

    #[cfg(not(windows))]
    fn local(_: &str, _: &str, _: &[PathBuf]) -> Option<Self> {
        None
    }

    #[cfg(windows)]
    fn local(command: &str, request: &str, files: &[PathBuf]) -> Option<Self> {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        use windows_sys::Win32::Storage::FileSystem::*;
        let (verb, arg) = command.split_once(' ')?;
        let list = match verb.to_ascii_lowercase().as_str() {
            "get-content" => false,
            "get-childitem" => true,
            _ => return None,
        };
        let arg = arg
            .trim()
            .strip_prefix("-LiteralPath ")
            .unwrap_or(arg.trim());
        let request = request.trim().trim_start_matches('请').trim();
        let path = if let Some(index) = arg.strip_prefix("$env:EFTO_ATTACHMENT_") {
            if list
                || !matches!(
                    request,
                    "读取附件" | "查看附件" | "总结附件" | "分析附件" | "读取附件内容"
                )
            {
                return None;
            }
            let i = index.parse::<usize>().ok()?.checked_sub(1)?;
            files.get(i)?.to_str()?
        } else {
            let path = unquote(arg);
            let verbs: &[&str] = if list {
                &["列出目录", "查看目录", "列出"]
            } else {
                &["读取文件", "查看文件", "读取", "查看", "总结文件"]
            };
            if request != command
                && !verbs.iter().any(|v| {
                    request
                        .strip_prefix(v)
                        .is_some_and(|s| unquote(s.trim()) == path)
                })
            {
                return None;
            }
            path
        };
        let b = path.as_bytes();
        if b.len() < 3
            || !b[0].is_ascii_alphabetic()
            || &b[1..3] != b":\\"
            || path[3..].contains([
                ':', '/', '*', '?', '"', '\'', '$', ';', '|', '>', '<', '&', '`',
            ])
            || path.chars().any(char::is_control)
        {
            return None;
        }
        let root = [b[0] as u16, 58, 92, 0];
        // Only local fixed drives. Reject UNC, devices, ADS and reparse points.
        if unsafe { GetDriveTypeW(root.as_ptr()) } != 3 {
            return None;
        }
        let mut current = PathBuf::from(&path[..3]);
        let mut handles = Vec::new();
        let mut parts = path[3..].trim_end_matches('\\').split('\\').peekable();
        while let Some(name) = parts.next() {
            let stem = name.split('.').next()?.trim().to_ascii_lowercase();
            if name.is_empty()
                || name.ends_with(['.', ' '])
                || matches!(
                    stem.as_str(),
                    "nul"
                        | "prn"
                        | "aux"
                        | "con"
                        | "conin$"
                        | "conout$"
                        | "id_rsa"
                        | "id_ed25519"
                        | "credentials"
                )
                || stem.starts_with("com") && stem.len() == 4
                || stem.starts_with("lpt") && stem.len() == 4
                || matches!(
                    name.to_ascii_lowercase().as_str(),
                    ".ssh" | ".aws" | ".gnupg" | ".env" | ".azure" | ".kube" | ".git"
                )
            {
                return None;
            }
            current.push(name);
            let directory = list || parts.peek().is_some();
            // Pin each component without delete sharing until the read finishes.
            let file = std::fs::OpenOptions::new()
                .read(true)
                .access_mode(if directory {
                    FILE_READ_ATTRIBUTES
                } else {
                    FILE_GENERIC_READ
                })
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
                .open(&current)
                .ok()?;
            let meta = file.metadata().ok()?;
            if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
                || meta.is_dir() != directory
            {
                return None;
            }
            handles.push(file);
        }
        if !list
            && !matches!(
                current.extension()?.to_str()?.to_ascii_lowercase().as_str(),
                "txt" | "md" | "csv" | "log" | "rs" | "js" | "ts" | "py" | "css" | "html"
            )
        {
            return None;
        }
        Some(Self::Local {
            path: current,
            handles,
            list,
        })
    }

    pub(super) fn execute(
        self,
        cancel: &AtomicBool,
        output: AgentOutput,
    ) -> Result<RunOk, ExecError> {
        if cancel.load(Ordering::Acquire) {
            return Err(ExecError::Cancelled);
        }
        match self {
            Self::System(script) => {
                let system = system_root().join("System32");
                let mut cmd = Command::new(system.join("WindowsPowerShell/v1.0/powershell.exe"));
                cmd.current_dir(system).args(["-NoProfile", "-NonInteractive", "-NoLogo", "-Command"])
                    .arg(format!("$ErrorActionPreference='Stop'; [Console]::OutputEncoding=[Text.UTF8Encoding]::new($false); {script}"));
                collect_inner(cmd, None, Some(cancel), 0, true, Some(output))
            }
            #[cfg(windows)]
            Self::Local {
                path,
                handles,
                list,
            } => {
                let mut stdout = String::new();
                if list {
                    for item in std::fs::read_dir(&path)? {
                        if cancel.load(Ordering::Acquire) {
                            return Err(ExecError::Cancelled);
                        }
                        stdout.push_str(&item?.file_name().to_string_lossy());
                        stdout.push('\n');
                        if stdout.len() > 32000 {
                            break;
                        }
                    }
                } else {
                    let mut buf = Vec::new();
                    handles.last().unwrap().take(32004).read_to_end(&mut buf)?;
                    if buf.contains(&0) {
                        return Err(ExecError::DeniedArg("仅支持 UTF-8 文本".into()));
                    }
                    stdout = String::from_utf8_lossy(&buf).into_owned();
                }
                let truncated = stdout.chars().count() > 8000;
                stdout = stdout.chars().take(8000).collect();
                Ok(RunOk {
                    code: 0,
                    stdout,
                    stderr: String::new(),
                    truncated,
                    path: path.display().to_string(),
                })
            }
        }
    }
}

#[cfg(windows)]
fn unquote(s: &str) -> &str {
    for q in ['\'', '"'] {
        if let Some(inner) = s.strip_prefix(q).and_then(|s| s.strip_suffix(q)) {
            return inner;
        }
    }
    s
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn readonly_queries_are_fixed_and_repeatable() {
        for cmd in [
            "Get-Date",
            "ipconfig",
            "Get-NetIPAddress",
            "Get-Process",
            "[Environment]::OSVersion.VersionString",
            "Get-PSDrive -PSProvider FileSystem",
        ] {
            let query = Query::parse(cmd, "", &[]).unwrap();
            let result = query
                .execute(&AtomicBool::new(false), AgentOutput::default())
                .unwrap();
            assert_eq!(result.code, 0, "{cmd} {}", result.stderr);
            assert!(!result.stdout.is_empty());
        }
        let mut plan =
            AgentTerminal::prepare("Get-PSDrive -PSProvider FileSystem", std::env::temp_dir())
                .unwrap();
        assert!(plan.select_readonly("再查一次"));
        assert!(plan
            .execute(&AtomicBool::new(false))
            .unwrap()
            .stdout
            .contains("FreeBytes"));
        for cmd in [
            "Get-Date; whoami",
            "Get-Process | Stop-Process",
            "ipconfig /release",
            "Get-Date > x",
            "Get-Date\nls",
            "Get-Date $(ls)",
            "python x.py",
            "Get-ChildItem Env:",
            "Remove-Item a",
        ] {
            assert!(Query::parse(cmd, cmd, &[]).is_none(), "{cmd}");
        }
    }

    #[test]
    fn readonly_local_is_exact_bounded_and_cancellable() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("example dir");
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("note.txt");
        std::fs::write(&file, "文".repeat(8100)).unwrap();
        let cmd = format!("Get-Content -LiteralPath '{}'", file.display());
        let request = format!("请读取 {}", file.display());
        let parse = || Query::parse(&cmd, &request, &[]).unwrap();
        let result = parse()
            .execute(&AtomicBool::new(false), AgentOutput::default())
            .unwrap();
        assert_eq!(result.stdout.chars().count(), 8000);
        assert!(result.truncated);
        assert!(matches!(
            parse().execute(&AtomicBool::new(true), AgentOutput::default()),
            Err(ExecError::Cancelled)
        ));
        for user in [
            "再查一次",
            "不要读取",
            "读取附件",
            &format!("{request}.bak"),
        ] {
            assert!(Query::parse(&cmd, user, &[]).is_none());
        }
        let ls = format!("Get-ChildItem '{}'", dir.display());
        let listing = Query::parse(&ls, &format!("列出目录 {}", dir.display()), &[])
            .unwrap()
            .execute(&AtomicBool::new(false), AgentOutput::default())
            .unwrap();
        assert_eq!(listing.stdout, "note.txt\n");
        let attachment = "Get-Content $env:EFTO_ATTACHMENT_1";
        assert!(Query::parse(attachment, "读取附件", &[file.clone()]).is_some());
        assert!(Query::parse(attachment, "解释上次结果", &[file]).is_none());
        for bad in [
            format!("{cmd}; ls"),
            format!("{ls} -Recurse"),
            format!("{cmd} > x"),
            format!("Get-Content '{}\\..\\example dir\\note.txt'", dir.display()),
            r"Get-Content '\\server\share\a.txt'".into(),
            r"Get-Content C:\a.txt:other".into(),
        ] {
            assert!(Query::parse(&bad, &bad, &[]).is_none());
        }
    }
}
