//! A face made from its text (a browser's way: fetched, no files) is the
//! face opened from its file: the same size, the same picture.

use frame::live::LiveSurface;

#[test]
fn a_face_from_its_text_paints_as_the_face_from_its_file() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../frame-view/surfaces/knob-meter.frame");
    let text = std::fs::read_to_string(&path).expect("the face's markup");
    let assets = frame::document::io::read_assets(&path).expect("its sidecar");
    let mut opened = LiveSurface::open(&path, None).expect("opened from its file");
    let mut made = LiveSurface::from_text(&text, assets, None).expect("made from its text");
    assert_eq!(made.content_size(), opened.content_size());
    let picture = |surface: &mut LiveSurface| {
        surface.set_animate(false);
        let mut scene = anyrender::Scene::new();
        surface.paint_vectors_at(
            &mut scene,
            320.0,
            200.0,
            kurbo::Affine::IDENTITY.as_coeffs(),
        );
        scene
    };
    assert!(
        picture(&mut made) == picture(&mut opened),
        "the same picture"
    );
    // Text that isn't a face is refused, not a blank surface.
    assert!(LiveSurface::from_text("<Page", Default::default(), None).is_err());
}

#[test]
fn a_sidecar_manifest_lists_its_files_and_refuses_one_outside_its_folder() {
    let manifest = r#"{"format":1,"assets":[{"id":"abc","mime":"image/png","file":"abc.png"}]}"#;
    let files = frame::document::io::manifest_files(manifest).expect("a manifest");
    assert_eq!(files.len(), 1);
    assert_eq!(
        (files[0].1.as_str(), files[0].2.as_str()),
        ("image/png", "abc.png")
    );
    let outside = r#"{"format":1,"assets":[{"id":"abc","mime":"image/png","file":"../x.png"}]}"#;
    assert!(frame::document::io::manifest_files(outside).is_err());
}
