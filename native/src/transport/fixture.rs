// 仅由测试通过 rustc 编译到临时目录。这个子进程只回显预定的协议帧。
use std::fs::File;
use std::io::{BufRead, BufReader, Write};

#[cfg(unix)]
fn pipes(args: &[String]) -> (File, File) {
    use std::os::fd::FromRawFd;
    assert_eq!(args, ["--remote-debugging-pipe"]);
    unsafe { (File::from_raw_fd(3), File::from_raw_fd(4)) }
}

#[cfg(windows)]
fn pipes(args: &[String]) -> (File, File) {
    use std::os::windows::io::FromRawHandle;
    assert_eq!(args.len(), 2);
    assert_eq!(args[0], "--remote-debugging-pipe");
    let pair = args[1]
        .strip_prefix("--remote-debugging-io-pipes=")
        .unwrap();
    let (read, write) = pair.split_once(',').unwrap();
    unsafe {
        (
            File::from_raw_handle(read.parse::<usize>().unwrap() as _),
            File::from_raw_handle(write.parse::<usize>().unwrap() as _),
        )
    }
}

fn main() {
    let (input, mut output) = pipes(&std::env::args().skip(1).collect::<Vec<_>>());
    for (n, frame) in BufReader::new(input).split(0).enumerate() {
        let text = String::from_utf8(frame.unwrap()).unwrap();
        assert!(text.contains(&format!("\"id\":{}", n + 1)));
        match n {
            0 => {
                assert!(text.contains("\"method\":\"Target.getTargets\""));
                output
                    .write_all(
                        b"{bad}\0{\"method\":\"Target.targetCreated\",\"params\":{}}\0{\"id\":1,",
                    )
                    .unwrap();
                output.write_all("{\"unused\":0}".as_bytes()).ok(); // 后续的合法帧不受错误帧影响
                output.write_all(b"}\0").unwrap();
                output
                    .write_all("{\"id\":1,\"result\":{\"name\":\"桌面\"}}\0".as_bytes())
                    .unwrap();
            }
            1 => assert!(text.contains("\"method\":\"Target.getTargets\"")),
            2 => {
                assert!(text.contains("\"sessionId\":\"local\""));
                output
                    .write_all(b"{\"id\":2,\"result\":{}}\0{\"id\":3,\"error\":{}}\0")
                    .unwrap();
            }
            3 => {
                output.write_all(b"{\"id\":4,\"result\":{}}\0").unwrap();
                std::process::exit(23);
            }
            _ => panic!("unexpected request"),
        }
    }
}
