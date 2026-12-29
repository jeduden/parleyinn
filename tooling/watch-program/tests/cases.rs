//! The fifteen ways a check can read a file that the watch program has
//! to see or refuse (ADR-2612231100, ENG-48). A case the watch program
//! sees puts the path in the report; a case it cannot see puts a reason
//! in `not_stored`, so no pass is stored.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test's helpers unwrap: a failure is the assertion"
)]

mod support;

use std::io::{Read, Write};
use std::os::unix::net::UnixListener;
use std::time::{Duration, Instant};

use support::World;

/// How long the service waits for its client.
const DEADLINE: Duration = Duration::from_secs(60);

/// The research's probe program: each argument reads one way.
const PROBE: &str = r#"
#define _GNU_SOURCE
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>
#include <dirent.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/mman.h>
#include <linux/io_uring.h>
static char b[4096];
int main(int c,char**v){
  if(!strcmp(v[1],"open")){int f=open("data/open.txt",O_RDONLY);read(f,b,99);}
  if(!strcmp(v[1],"raw")){int f=syscall(SYS_openat,AT_FDCWD,"data/raw.txt",O_RDONLY);syscall(SYS_read,f,b,99);}
  if(!strcmp(v[1],"mmap")){int f=open("data/mmap.txt",O_RDONLY);char*p=mmap(0,4096,PROT_READ,MAP_PRIVATE,f,0);b[0]=p[0];}
  if(!strcmp(v[1],"statx")){struct stat s;stat("data/statx.txt",&s);}
  if(!strcmp(v[1],"access")){access("data/access.txt",R_OK);access("data/absent.txt",R_OK);}
  if(!strcmp(v[1],"readlink")){readlink("data/link",b,99);}
  if(!strcmp(v[1],"getdents")){DIR*d=opendir("data");while(readdir(d));}
  if(!strcmp(v[1],"fdinherit")){read(3,b,99);}
  if(!strcmp(v[1],"uring")){
    struct io_uring_params p={0};
    if(syscall(SYS_io_uring_setup,4,&p)<0){return 3;}
  }
  return 0;}
"#;

#[test]
fn case_01_a_libc_open_is_seen() {
    let world = World::new();
    let probe = world.probe(PROBE, &[]);
    let report = world.watch(&[&probe, "open"]);

    assert!(report.opened("data/open.txt"), "{report:?}");
    assert_eq!(report.reasons(), Vec::<String>::new(), "{report:?}");
}

#[test]
fn case_02_a_static_binary_is_seen() {
    let world = World::new();
    let probe = world.probe(PROBE, &["-static"]);
    let report = world.watch(&[&probe, "open"]);

    assert!(report.opened("data/open.txt"), "{report:?}");
}

#[test]
fn case_03_a_raw_openat_is_seen() {
    let world = World::new();
    let probe = world.probe(PROBE, &[]);
    let report = world.watch(&[&probe, "raw"]);

    assert!(report.opened("data/raw.txt"), "{report:?}");
}

#[test]
fn case_04_a_mapped_file_is_seen() {
    let world = World::new();
    let probe = world.probe(PROBE, &[]);
    let report = world.watch(&[&probe, "mmap"]);

    assert!(report.opened("data/mmap.txt"), "{report:?}");
}

#[test]
fn case_05_a_file_only_stated_is_seen_with_its_size() {
    let world = World::new();
    let probe = world.probe(PROBE, &[]);
    let report = world.watch(&[&probe, "statx"]);

    assert_eq!(report.kind("data/statx.txt"), "file", "{report:?}");
    assert_eq!(report.size("data/statx.txt"), Some(5), "{report:?}");
}

#[test]
fn case_06_a_probe_for_an_absent_file_is_seen() {
    let world = World::new();
    let probe = world.probe(PROBE, &[]);
    let report = world.watch(&[&probe, "access"]);

    assert_eq!(report.kind("data/absent.txt"), "absent", "{report:?}");
    assert_eq!(report.kind("data/access.txt"), "file", "{report:?}");
}

#[test]
fn case_07_a_read_link_is_seen_with_its_target() {
    let world = World::new();
    let probe = world.probe(PROBE, &[]);
    let report = world.watch(&[&probe, "readlink"]);

    assert_eq!(report.kind("data/link"), "link", "{report:?}");
    assert_eq!(report.target("data/link"), "t1.txt", "{report:?}");
}

#[test]
fn case_08_a_listed_folder_is_seen_with_its_names() {
    let world = World::new();
    let probe = world.probe(PROBE, &[]);
    let report = world.watch(&[&probe, "getdents"]);

    let names = report.folder("data");
    assert!(names.contains(&"open.txt".to_owned()), "{report:?}");
}

#[test]
fn case_09_an_io_uring_is_refused() {
    let world = World::new();
    let probe = world.probe(PROBE, &[]);
    let report = world.watch(&[&probe, "uring"]);

    // Some hosts refuse io_uring, Docker's default seccomp profile
    // among them: the probe then ends with 3, and no hidden open exists.
    // The refusal of a setup that succeeds is proven from a trace.
    if report.status == Some(3) {
        eprintln!("skipped: this host refuses io_uring_setup");
        assert_eq!(report.reasons(), ["failed"], "{report:?}");
        return;
    }
    assert_eq!(report.status, Some(0), "{report:?}");
    assert_eq!(report.reasons(), ["io-uring"], "{report:?}");
    assert!(!report.complete(), "{report:?}");
}

#[test]
fn case_11_a_script_is_seen_as_a_started_program() {
    let world = World::new();
    world.executable("data/s.sh", "#!/bin/sh\n:\n");
    let report = world.watch(&["./data/s.sh"]);

    assert!(report.started("data/s.sh"), "{report:?}");
}

#[test]
fn case_12_the_interpreter_and_the_loader_are_seen() {
    let world = World::new();
    // A program built here, so it has a loader on any host.
    let interpreter = world.probe(PROBE, &[]);
    world.executable("s.sh", &format!("#!{interpreter}\n"));
    let report = world.watch(&["./s.sh"]);

    assert!(report.opened("probe"), "{report:?}");
    let script = report.program("s.sh");
    assert_eq!(script["interpreter"], interpreter.as_str(), "{report:?}");
    let loader = script["loader"].as_str().unwrap_or_default();
    assert!(loader.starts_with('/'), "{report:?}");
    assert!(report.opened(loader), "{report:?}");
}

#[test]
fn case_13_a_service_that_reads_for_the_check_is_refused() {
    let world = World::new();
    let socket = world.path("daemon.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    // Not joined: a check that never connects must fail, not hang.
    listener.set_nonblocking(true).unwrap();
    std::thread::spawn(move || {
        let until = Instant::now() + DEADLINE;
        let mut client = loop {
            match listener.accept() {
                Ok((client, _)) => break client,
                Err(_) if Instant::now() < until => std::thread::sleep(DEADLINE / 6000),
                Err(e) => panic!("no client: {e}"),
            }
        };
        client.set_nonblocking(false).unwrap();
        client.set_read_timeout(Some(DEADLINE)).unwrap();
        let mut path = String::new();
        client.read_to_string(&mut path).unwrap();
        client.write_all(&std::fs::read(path).unwrap()).unwrap();
    });
    let asked = world.write("data/asked.txt", "answer");
    let ask = format!(
        "import socket\ns=socket.socket(socket.AF_UNIX)\ns.settimeout(60)\ns.connect('{socket}')\n\
         s.sendall(b'{asked}')\ns.shutdown(1)\nassert s.recv(99) == b'answer'"
    );
    let report = world.watch(&["python3", "-c", &ask]);

    // The service did read the file for the check.
    assert_eq!(report.status, Some(0), "{report:?}");
    assert!(
        report.reasons().contains(&"service-call".to_owned()),
        "{report:?}"
    );
    assert!(!report.complete(), "{report:?}");
}

#[test]
fn case_14_a_file_read_through_a_link_of_proc_is_seen() {
    let world = World::new();
    let checkout = world.checkout().display().to_string();
    let script = format!(
        "cat /proc/self/cwd/data/open.txt '/proc/self/root{checkout}/data/raw.txt' \
         && cat /dev/fd/3 3>>data/statx.txt"
    );
    let report = world.watch(&["sh", "-c", &script]);

    for name in ["open", "raw", "statx"] {
        let name = format!("data/{name}.txt");
        assert!(report.digested(&name), "{name}: {report:?}");
        assert_eq!(report.kind(&name), "file", "{name}: {report:?}");
    }
    assert_eq!(report.reasons(), Vec::<String>::new(), "{report:?}");
}

#[test]
fn case_15_a_name_used_through_such_a_link_is_seen_or_refused() {
    let world = World::new();
    let report = world.watch(&["sh", "-c", "test ! -e /proc/self/cwd/data/new.txt"]);

    assert_eq!(report.kind("data/new.txt"), "absent", "{report:?}");
    assert_eq!(report.reasons(), Vec::<String>::new(), "{report:?}");

    // The trace does not tell which folder the descriptor holds.
    for used in ["test ! -e", "cat"] {
        let name = if used == "cat" { "open.txt" } else { "new.txt" };
        let script = format!("{used} /proc/self/fd/3/{name} 3<data");
        let report = world.watch(&["sh", "-c", &script]);

        assert_eq!(report.status, Some(0), "{report:?}");
        assert_eq!(report.reasons(), ["trace-unreadable"], "{report:?}");
        assert!(!report.complete(), "{report:?}");
    }
}
