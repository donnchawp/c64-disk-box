use crate::sides::sides;
use std::path::PathBuf;

fn found(title: &str, files: &[&str]) -> Vec<String> {
    let f: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
    sides(&f, title).iter().map(|p| p.to_string_lossy().into_owned()).collect()
}

#[test]
fn disk_sides_are_told_apart_from_extras_and_versions() {
    // Real names from the Top 200 demos: title, files given, sides expected in order.
    let cases: &[(&str, &[&str], &[&str])] = &[
        ("The Lab", &["extras.d64", "side2.d64", "side1.d64"], &["side1.d64", "side2.d64"]),
        ("XXX", &["XXX Side #2 [Lethargy].d64", "XXX Side #1 [Lethargy].d64"], &["XXX Side #1 [Lethargy].d64", "XXX Side #2 [Lethargy].d64"]),
        ("GoatLight", &["GoatLight(B).d64", "GoatLight(A).d64"], &["GoatLight(A).d64", "GoatLight(B).d64"]),
        ("Monumentum", &["Monumentum-Side_2-Hitmen.d64", "Monumentum-Side_1-Hitmen.d64"], &["Monumentum-Side_1-Hitmen.d64", "Monumentum-Side_2-Hitmen.d64"]),
        ("Edge of Disgrace", &["EdgeOfDisgrace_1b.d64", "EdgeOfDisgrace_0.d64", "EdgeOfDisgrace_1a.d64"], &["EdgeOfDisgrace_0.d64", "EdgeOfDisgrace_1a.d64", "EdgeOfDisgrace_1b.d64"]),
        ("Uncensored", &["boozedemo1.d64", "boozedemo2.d64", "Uncensored_1.d64", "Uncensored_2.d64"], &["Uncensored_1.d64", "Uncensored_2.d64"]),
        ("No Bounds", &["a/NB-Side1.d64", "a/NB-Side2.d64", "a/src/No Bounds 1.d64", "a/src/No Bounds 2.d64"], &["a/NB-Side1.d64", "a/NB-Side2.d64"]),
        ("Mojo", &["Mojo_Side1.D64", "Mojo_Side2.D64"], &["Mojo_Side1.D64", "Mojo_Side2.D64"]),
        ("Pipes'n'Lines", &["pipesnlines.d64", "pipesnlines_100percent.d64", "pipes_part_1.sid", "pipes_part_2.sid"], &[]),
        ("Carmilla", &["carmilla.d64"], &[]),
    ];
    for (title, files, want) in cases {
        assert_eq!(found(title, files), *want, "{title}");
    }
}
