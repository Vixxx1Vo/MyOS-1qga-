use myos_builder::write_poshalka;
use std::{fs, path::PathBuf};

#[test]
fn built_rootfs_contains_exact_poshalka_text_for_root_and_new_users() {
    let root = std::env::temp_dir().join(format!("myos-rootfs-integration-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    write_poshalka(&root).expect("write rootfs metadata");

    let expected = "Разработчик гей";
    assert_eq!(fs::read_to_string(root.join("root/Poshalka.txt")).unwrap(), expected);
    assert_eq!(fs::read_to_string(root.join("etc/skel/Poshalka.txt")).unwrap(), expected);

    let _ = fs::remove_dir_all(PathBuf::from(root));
}
