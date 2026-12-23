use std::process::{Command, Output};

fn arch() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_arch"));
    cmd.arg("prove");
    cmd
}

fn report(out: Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

#[test]
fn rejects_unsupported_targets_before_starting_tools() {
    for (args, reason) in [
        (
            vec!["tests/axi_dma/S2mmFifo.arch", "--top", "Mm2sFifo"],
            "no matching FIFO",
        ),
        (
            vec!["tests/axi_dma/Mm2sFifo.arch", "--width", "0"],
            "UInt width",
        ),
    ] {
        let out = arch().args(args).output().unwrap();
        assert!(!out.status.success());
        let log = report(out);
        assert!(log.contains(reason), "{log}");
    }
}

#[test]
#[ignore = "requires Yosys and the Lean toolchain pinned in proofs/lean_yosys"]
fn fifo_rtl_proofs_and_mutation() {
    let tmp = tempfile::tempdir().unwrap();
    for (source, name, width) in [
        ("tests/axi_dma/Mm2sFifo.arch", "Mm2sFifo", 33),
        ("tests/axi_dma/S2mmFifo.arch", "S2mmFifo", 32),
        ("examples/nic400/IncrHwdataFifo.arch", "IncrHwdataFifo", 32),
    ] {
        let mut cmd = arch();
        cmd.arg(source).arg("--out-dir").arg(tmp.path().join(name));
        if width == 33 {
            cmd.args(["--width", "33"]);
        }
        let out = cmd.output().unwrap();
        let ok = out.status.success();
        let log = report(out);
        assert!(
            ok && log.contains(&format!("PROVED {name} (depth 16, width {width})"))
                && log.contains("Fifo.eventual_delivery")
                && !log.contains("sorryAx"),
            "{log}"
        );
        println!("{log}");
    }
    // Keep the same proof and regenerate the transition relation with inverted writes.
    let dir = tmp.path().join("Mm2sFifo");
    reject_mutation(&dir, "<= push_data;", "<= ~push_data;");
}

fn reject_mutation(dir: &std::path::Path, original: &str, replacement: &str) {
    let file = dir.join("fifo.sv");
    let rtl = std::fs::read_to_string(&file).unwrap();
    let mutant = rtl.replace(original, replacement);
    assert_ne!(rtl, mutant);
    std::fs::write(&file, mutant).unwrap();
    assert!(Command::new("yosys")
        .current_dir(dir)
        .args(["-qs", "fifo.ys"])
        .status()
        .unwrap()
        .success());
    let out = Command::new("lake")
        .current_dir("proofs/lean_yosys")
        .args(["env", "lean", "-s131072"])
        .arg(dir.join("Fifo.lean"))
        .output()
        .unwrap();
    std::fs::write(file, rtl).unwrap();
    assert!(!out.status.success());
    let log = report(out);
    assert!(log.contains("The prover found a counterexample"), "{log}");
}

#[test]
fn rejects_two_clocks_in_one_domain() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("bad.arch");
    let rtl = include_str!("../examples/nic400/Nic400ArCdcFifo.arch");
    std::fs::write(&file, rtl.replace("Clock<SClkDom>", "Clock<MClkDom>")).unwrap();
    let out = arch().arg(file).output().unwrap();
    assert!(!out.status.success());
    let log = report(out);
    assert!(log.contains("distinct domains"), "{log}");
}

#[test]
#[ignore = "requires Yosys and the Lean toolchain pinned in proofs/lean_yosys"]
fn dual_clock_fifo_proofs_and_mutations() {
    let tmp = tempfile::tempdir().unwrap();
    for (name, depth, width) in [
        ("Nic400ArCdcFifo", 8, 64),
        ("Nic400RCdcFifo", 8, 38),
        ("Nic400GpvArCdcFifo", 8, 45),
        ("Nic400GpvAwCdcFifo", 8, 45),
        ("Nic400GpvBCdcFifo", 8, 6),
        ("Nic400GpvRCdcFifo", 8, 39),
        ("Nic400GpvWCdcFifo", 8, 37),
        ("AsyncBridge", 32, 8),
    ] {
        let source = if name == "AsyncBridge" {
            "examples/async_fifo.arch".to_owned()
        } else {
            format!("examples/nic400/{name}.arch")
        };
        let out = arch()
            .arg(source)
            .arg("--out-dir")
            .arg(tmp.path().join(name))
            .output()
            .unwrap();
        let ok = out.status.success();
        let log = report(out);
        assert!(
            ok && log.contains(&format!("PROVED {name} (depth {depth}, width {width})"))
                && log.contains("Fifo.crossing")
                && log.contains("Fifo.eventual_delivery")
                && !log.contains("sorryAx"),
            "{log}"
        );
        println!("{log}");
    }
    let dir = tmp.path().join("Nic400GpvBCdcFifo");
    reject_mutation(
        &dir,
        "wr_ptr_gray_sync <= wr_ptr_gray_s1;",
        "wr_ptr_gray_sync <= wr_ptr_gray;",
    );
    reject_mutation(&dir, "posedge rd_clk", "posedge wr_clk");
    reject_mutation(&dir, "<= push_data;", "<= ~push_data;");
}
