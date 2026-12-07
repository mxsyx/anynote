use anynote_desktop::instance::{self, Instance};
use std::{
    io::Read,
    path::PathBuf,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

fn directory() -> PathBuf {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tmp");
    std::fs::create_dir_all(&root).unwrap();
    root.canonicalize().unwrap().join(format!(
        "anynote.platform.{}.{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ))
}

#[test]
fn activation_and_crash_recovery() {
    let directory = directory();
    let Instance::Primary(guard, activations) = instance::acquire(&directory).unwrap() else {
        panic!("expected owner")
    };
    let mut secondary = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "instance_child"])
        .env("ANYNOTE_TEST_INSTANCE", &directory)
        .env("ANYNOTE_TEST_SECONDARY", "1")
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    assert!(secondary.wait().unwrap().success());
    let deadline = Instant::now() + Duration::from_secs(5);
    while activations.try_recv().is_err() {
        assert!(Instant::now() < deadline, "activation did not arrive");
        std::thread::sleep(Duration::from_millis(10));
    }
    drop(guard);
    let mut primary = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "instance_child"])
        .env("ANYNOTE_TEST_INSTANCE", &directory)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !directory.join("ready").exists() {
        assert!(Instant::now() < deadline, "child owner did not start");
        std::thread::sleep(Duration::from_millis(10));
    }
    primary.kill().unwrap();
    primary.wait().unwrap();
    let Instance::Primary(guard, _) = instance::acquire(&directory).unwrap() else {
        panic!("lock remained after crash")
    };
    drop(guard);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
#[ignore = "subprocess fixture invoked by activation_and_crash_recovery"]
fn instance_child() {
    let directory = PathBuf::from(std::env::var_os("ANYNOTE_TEST_INSTANCE").unwrap());
    let instance = instance::acquire(&directory).unwrap();
    if std::env::var_os("ANYNOTE_TEST_SECONDARY").is_some() {
        assert!(matches!(instance, Instance::Activated));
    } else {
        assert!(matches!(instance, Instance::Primary(..)));
        std::fs::write(directory.join("ready"), b"ready").unwrap();
        let _ = std::io::stdin().read(&mut [0]);
    }
}

#[test]
fn binary_process_probe_does_not_initialize_window_system() {
    let output = Command::new(env!("CARGO_BIN_EXE_anynote-desktop"))
        .arg("--platform-probe")
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["child_process"], "passed");
    assert_eq!(report["window"], "not_tested");
}

#[test]
fn file_arguments_reach_running_instance_without_starting_another_window() {
    let directory = directory();
    let Instance::Primary(guard, activations) = instance::acquire(&directory).unwrap() else {
        panic!("expected owner");
    };
    let files = [
        directory.join("网页 100% #1.anyclip"),
        directory.join("第二篇.ANYCLIP"),
    ];
    let result = Command::new(env!("CARGO_BIN_EXE_anynote-desktop"))
        .arg("--")
        .args(&files)
        .env("ANYNOTE_RUST_STATE_DIR", &directory)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(activations.recv_blocking().unwrap(), files);
    let rejected = Command::new(env!("CARGO_BIN_EXE_anynote-desktop"))
        .arg(directory.join("wrong.txt"))
        .env("ANYNOTE_RUST_STATE_DIR", &directory)
        .output()
        .unwrap();
    assert!(!rejected.status.success());
    assert!(activations.try_recv().is_err());
    drop(guard);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn incomplete_file_activation_does_not_block_shutdown() {
    use interprocess::local_socket::{GenericFilePath, Stream, prelude::*};
    let directory = directory();
    let Instance::Primary(guard, _) = instance::acquire(&directory).unwrap() else {
        panic!()
    };
    let socket = directory.join("desktop.instance.sock");
    let stream = Stream::connect(socket.to_fs_name::<GenericFilePath>().unwrap()).unwrap();
    std::thread::sleep(Duration::from_millis(30));
    let start = Instant::now();
    drop(guard);
    assert!(start.elapsed() < Duration::from_secs(1));
    drop(stream);
    std::fs::remove_dir_all(directory).unwrap();
}
