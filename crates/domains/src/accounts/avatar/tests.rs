use std::path::Path;

use super::avatar_path;

#[test]
fn avatar_path_rejects_traversal() {
    let dir = Path::new("/avatars");

    assert_eq!(avatar_path(dir, 123, "thumb", "avatar-abc.png"), Some(dir.join("000/000/123/thumb/avatar-abc.png")));

    for name in ["", ".hidden", "../evil.png", "a/b.png", "a\\b.png"] {
        assert_eq!(avatar_path(dir, 123, "thumb", name), None, "{name}");
    }
}
