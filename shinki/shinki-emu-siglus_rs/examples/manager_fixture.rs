//! Emit only generated data for a disposable Manager headless regression.
#[path = "../../../crates/siglus_scene_vm/tests/support/scene_fixture.rs"]
mod scene_fixture;
use scene_fixture::{Code, gameexe, scene_chunk, scene_pack};
use siglus_scene_vm::runtime::forms::codes::{
    ELM_GLOBAL_OWARI, ELM_GLOBAL_SAVEPOINT, ELM_GLOBAL_SYSCOM, ELM_GLOBAL_TIMEWAIT,
    ELM_GLOBAL_TIMEWAIT_KEY, syscom_op,
};
use std::{fs, path::PathBuf};

fn main() -> std::io::Result<()> {
    let dir = PathBuf::from(std::env::args_os().nth(1).expect("new fixture directory"));
    fs::create_dir(&dir)?;
    // A successful quick load restores the savepoint. Falling through ends the game.
    let start = Code::default()
        .line(1)
        .command(&[ELM_GLOBAL_TIMEWAIT_KEY], &[700])
        .line(2)
        .command(&[ELM_GLOBAL_SAVEPOINT], &[])
        .line(3)
        .command(&[ELM_GLOBAL_TIMEWAIT], &[100])
        .line(4)
        .command(&[ELM_GLOBAL_SYSCOM, syscom_op::QUICK_SAVE], &[0, 0])
        .line(5)
        .command(&[ELM_GLOBAL_TIMEWAIT], &[300])
        .line(6)
        .command(&[ELM_GLOBAL_SYSCOM, syscom_op::QUICK_LOAD], &[0, 0])
        .line(7)
        .command(&[ELM_GLOBAL_OWARI], &[])
        .eof();
    let menu = Code::default().line(1).eof();
    fs::write(dir.join("Gameexe.dat"), gameexe(1280, "menu"))?;
    fs::write(
        dir.join("Scene.pck"),
        scene_pack(&[
            ("start", scene_chunk(&start, &[])),
            ("menu", scene_chunk(&menu, &[])),
        ]),
    )
}
