//! Exercise the desktop worker and its preview cache without a window.

#[path = "../../../crates/ink-desktop/src/exports/image.rs"]
mod worker;

#[path = "image_export/batch.rs"]
mod batch;

use ink_model::{ColorSpace, Document, Kind, Node};
use ink_scene::{ImageFormat, PictureError, PictureStep, Scene, film::Cancel, resolve};
use std::{fs, io, sync::Arc};
use tear_pbt::prelude::*;
use worker::{ImageStep, Key, Look, Previews, SceneId};

fn design(width: f32, height: f32, bright: bool, wide: bool) -> Document {
    let mut node = Node {
        id: "card".into(),
        kind: Kind::Frame,
        width,
        height,
        opacity: 0.5,
        fill: serde_json::from_str(r##"{"type":"solid","color":"#EF2738"}"##).unwrap(),
        ..Node::default()
    };
    node.appearance.headroom = bright.then_some(1.);
    node.appearance.color_space = wide.then_some(ColorSpace::DisplayP3);
    Document {
        roots: vec![node.id.clone()],
        nodes: [(node.id.clone(), node)].into(),
        ..Document::default()
    }
}

fn key(scene: &Arc<Scene>, format: Option<ImageFormat>) -> Key {
    Key {
        tab: 1,
        page: "page".into(),
        revision: 1,
        scene: SceneId(Arc::downgrade(scene)),
        ids: vec!["card".into()],
        format,
        look: Look {
            scale: 1.,
            background: None,
        },
    }
}

#[tear_pbt::test]
fn measurement_matches_the_file(
    kind: u8,
    size: u8,
    scale: u8,
    background: Option<[u8; 3]>,
    bright: bool,
    wide: bool,
) {
    let format = [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::WebP][usize::from(kind % 3)];
    let document = design(f32::from(size % 50) + 10., 19., bright, wide);
    let scene = Arc::new(resolve(&document));
    let mut job = key(&scene, Some(format));
    job.look = Look {
        scale: [0.5, 1., 2., 3., 4.][usize::from(scale % 5)],
        background,
    };
    let cancel = Cancel::default();
    let preview = job.preview(&cancel).unwrap();
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("card");
    let mut steps = vec![];
    let (size, warnings) = job
        .save(&document, &scene, &path, &cancel, |step| steps.push(step))
        .unwrap();
    let actual = fs::read(&path).unwrap();
    let picture =
        ink_scene::picture_on(&scene, &["card"], format, job.look.scale, background).unwrap();
    prop_assert_eq!(preview.bytes, Some(actual.len()));
    prop_assert_eq!(size, actual.len());
    prop_assert_eq!(preview.pixels, (picture.width, picture.height));
    prop_assert_eq!(
        preview.pixels,
        (preview.picture.width, preview.picture.height)
    );
    prop_assert_eq!(warnings, picture.warnings);
    prop_assert_eq!(actual, picture.bytes);
    let mut expected = vec![
        ImageStep::Picture(PictureStep::Drawing),
        ImageStep::Picture(PictureStep::Encoding),
    ];
    if bright && format == ImageFormat::Jpeg {
        expected.push(ImageStep::Picture(PictureStep::DrawingGainMap));
        expected.push(ImageStep::Picture(PictureStep::EncodingGainMap));
    }
    expected.push(ImageStep::Writing {
        written: 0,
        total: size,
    });
    expected.push(ImageStep::Writing {
        written: size,
        total: size,
    });
    prop_assert_eq!(steps, expected);
    prop_assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
}

#[test]
fn svg_keeps_the_chosen_background_and_scale() {
    let document = design(32., 24., true, true);
    let scene = Arc::new(resolve(&document));
    let mut job = key(&scene, None);
    job.look = Look {
        scale: 4.,
        background: Some([28, 16, 95]),
    };
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("card.svg");
    let (size, warnings) = job
        .save(&document, &scene, &path, &Cancel::default(), |_| {})
        .unwrap();
    let svg = ink_scene::portable_svg(
        &document,
        &scene,
        &["card"],
        ink_scene::SvgOptions {
            raster_scale: 4.,
            background: job.look.background,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(size, svg.markup.len());
    assert_eq!(fs::read_to_string(path).unwrap(), svg.markup);
    assert_eq!(warnings, svg.warnings);
}

#[test]
fn stop_before_work_and_at_every_reported_step() {
    let document = design(10., 12., true, false);
    let scene = Arc::new(resolve(&document));
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("card");
    for (format, count) in [
        (Some(ImageFormat::Png), 4),
        (Some(ImageFormat::Jpeg), 6),
        (Some(ImageFormat::WebP), 4),
        (None, 3),
    ] {
        let job = key(&scene, format);
        for stop in 0..=count {
            let cancel = Cancel::default();
            if stop == 0 {
                cancel.cancel();
            }
            let mut reported = 0;
            let result = job.save(&document, &scene, &path, &cancel, |_| {
                reported += 1;
                if reported == stop {
                    cancel.cancel();
                }
            });
            assert_eq!(reported, stop);
            assert_eq!(
                result.unwrap_err().downcast_ref(),
                Some(&PictureError::Cancelled)
            );
            assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
        }
    }
}

#[test]
fn cancelling_a_partial_write_cleans_only_the_private_file() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("card.png");
    let bytes = vec![7; 2 * 1024 * 1024];
    let cancel = Cancel::default();
    let error = worker::write_new(&path, &bytes, &cancel, |step| {
        if let ImageStep::Writing { written, total } = step
            && written > 0
            && written < total
        {
            assert!(!path.exists());
            fs::write(&path, b"mine").unwrap();
            cancel.cancel();
        }
    })
    .unwrap_err();
    assert_eq!(error.downcast_ref(), Some(&PictureError::Cancelled));
    assert_eq!(fs::read(&path).unwrap(), b"mine");
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
}

#[test]
fn existing_and_racing_files_win_even_after_the_last_byte() {
    let document = design(32., 24., false, false);
    let scene = Arc::new(resolve(&document));
    let job = key(&scene, Some(ImageFormat::Png));
    for exists in [true, false] {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("card.png");
        if exists {
            fs::write(&path, b"mine").unwrap();
        }
        let result = job.save(&document, &scene, &path, &Cancel::default(), |step| {
            assert!(!exists);
            if let ImageStep::Writing { written, total } = step
                && written == total
            {
                assert!(!path.exists());
                fs::write(&path, b"mine").unwrap();
            }
        });
        assert_eq!(
            result
                .unwrap_err()
                .downcast_ref::<io::Error>()
                .unwrap()
                .kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read(&path).unwrap(), b"mine");
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
    }
}

#[test]
fn large_selections_get_only_a_bounded_thumbnail_with_the_export_background() {
    let mut document = design(1200., 1600., false, false);
    let mut second = document.nodes["card"].clone();
    second.id = "second".into();
    second.x = 2000.;
    document.roots.push(second.id.clone());
    document.nodes.insert(second.id.clone(), second);
    let scene = Arc::new(resolve(&document));
    for (format, background, gap) in [
        (ImageFormat::Png, None, [0; 4]),
        (ImageFormat::Jpeg, None, [255; 4]),
        (ImageFormat::WebP, Some([12, 34, 56]), [12, 34, 56, 255]),
    ] {
        let mut job = key(&scene, Some(format));
        job.ids.push("second".into());
        job.look.background = background;
        let result = job.preview(&Cancel::default()).unwrap();
        assert_eq!(result.pixels, (3200, 1600));
        assert_eq!(result.bytes, None);
        assert_eq!((result.picture.width, result.picture.height), (320, 160));
        let middle = (320 * 80 + 160) * 4;
        assert_eq!(result.picture.rgba[middle..middle + 4], gap);
    }
}

#[test]
fn non_raster_formats_get_a_thumbnail_without_a_png_byte_count() {
    let scene = Arc::new(resolve(&design(40., 24., false, false)));
    let preview = key(&scene, None).preview(&Cancel::default()).unwrap();
    assert_eq!((preview.picture.width, preview.picture.height), (40, 24));
    assert_eq!(preview.bytes, None);
}

#[test]
fn motion_copy_publishes_only_a_finished_file() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("clip.gif");
    let clip = vec![9; 1024 * 1024 + 8];
    let cancel = Cancel::default();
    struct Stop<'a>(&'a Cancel);
    impl io::Read for Stop<'_> {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            self.0.cancel();
            Ok(0)
        }
    }
    let input = io::Read::chain(&clip[..], Stop(&cancel));
    let error = worker::copy_new(&path, input, &cancel).unwrap_err();
    assert_eq!(error.downcast_ref(), Some(&PictureError::Cancelled));
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
    worker::copy_new(&path, &clip[..], &Cancel::default()).unwrap();
    let error = worker::copy_new(&path, &b"other"[..], &Cancel::default()).unwrap_err();
    assert_eq!(
        error.downcast_ref::<io::Error>().unwrap().kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_eq!(fs::read(&path).unwrap(), clip);
}

#[test]
fn only_the_latest_request_can_supply_a_preview() {
    let document = design(8., 10., false, false);
    let scene = Arc::new(resolve(&document));
    let old = key(&scene, Some(ImageFormat::Png));
    let result = old.preview(&Cancel::default()).unwrap();
    let other = Arc::new(resolve(&document));
    for change in 0..8 {
        let mut new = old.clone();
        match change {
            0 => new.tab += 1,
            1 => new.page.push('2'),
            2 => new.revision += 1,
            3 => new.ids.push("second".into()),
            4 => new.format = Some(ImageFormat::Jpeg),
            5 => new.look.scale = 2.,
            6 => new.look.background = Some([255; 3]),
            _ => new.scene = SceneId(Arc::downgrade(&other)),
        }
        let mut previews = Previews::default();
        let first = previews.request(&old).unwrap();
        assert!(previews.request(&old).is_none());
        assert!(!first.is_cancelled());
        assert!(previews.request(&new).is_none());
        assert!(first.is_cancelled());
        previews.finish(old.clone(), Some(&new), Ok(result.clone()));
        assert!(previews.read(&new).is_none());
        assert!(previews.read(&old).is_none());
        assert!(previews.request(&new).is_some());
        // The view changed again between dispatch and delivery, without another request.
        previews.finish(new.clone(), Some(&old), Err("stale".into()));
        assert!(previews.read(&new).is_none());
        assert!(previews.request(&old).is_some());
        previews.finish(old.clone(), Some(&old), Ok(result.clone()));
        assert!(Arc::ptr_eq(&previews.read(&old).unwrap().unwrap(), &result));
        assert!(previews.read(&new).is_none());
        assert!(previews.request(&old).is_none());
        let next = previews.request(&new).unwrap();
        previews.pause();
        assert!(next.is_cancelled());
        previews.finish(new.clone(), Some(&new), Err("paused".into()));
        assert!(previews.read(&new).is_none());
    }
}
