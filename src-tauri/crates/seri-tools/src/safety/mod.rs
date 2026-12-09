pub mod fs_boundary;

pub use fs_boundary::{
    canonicalize_against_root, canonicalize_entry_against_root, folds_case, is_entry_inside_roots,
    is_inside_roots, match_path_denial, normalize_lexical, path_is_contained, paths_equal,
    resolve_against_root, walk_symlink_dual, windows_short_path, DualPathForms, MAX_SYMLINK_HOPS,
};
