//! Isolated release diagnostics. Timing and private bytes vary by machine.
//! Assert ownership and reuse invariants instead of absolute process counters.
use super::*;
use crate::pane::test_support::ProcessResources;

fn mark(label: &str, start: Instant) {
    let ms = start.elapsed().as_secs_f64() * 1000.;
    let s = ProcessResources::current();
    eprintln!(
        "MEM {label} time_ms={ms:.1} private_kib={} ws_kib={} handles={}",
        s.private / 1024,
        s.working_set / 1024,
        s.handles
    );
}

#[test]
#[ignore = "50,000 synthetic rows, run in a separate release test process"]
fn memory_probe_sort() {
    const ROWS: usize = 50_000;
    let _sta = crate::pane::test_support::apartment();
    let mut app = crate::pane::tests::test_state();
    let id = PanelId::new(1);
    // Drive each stage synchronously. No watch, disk reads, thumbnail jobs
    // or live windows contribute to the viewport timings.
    let (_scans, updates) = mpsc::channel();
    let (tx, images) = mpsc::channel();
    let request =
        Arc::new(Commands::with_sort((columns::index(FolderColumn::Type), false)).unwrap());
    app.folders.insert(
        id,
        Source::with_receivers(
            PathBuf::from(r"C:\test"),
            request,
            Arc::clone(&app.folder_images),
            updates,
            images,
        ),
    );
    let source = app.folders.get_mut(&id).unwrap();
    source.loading = false;
    let now = Instant::now();
    mark("start", now);
    source.items = (0..ROWS)
        .map(|i| {
            let ext = [
                "txt", "CSV", "png", "pdf", "webp", "txt", "docx", "txt", "json", "png",
            ][i % 10];
            let label = format!("File{:06}.{ext}", i * 1787 % ROWS);
            let mut row = tests::item(&label);
            row.details.size = Some(i as u64);
            row.details.modified = "2026/12/29 11:00".into();
            row
        })
        .collect();
    mark("rows", now);
    let t = Instant::now();
    assert!(sort_items(&mut source.items, (0, false)));
    mark("sort", t);
    eprintln!(
        "MEM item={} vec_reserved={}",
        size_of::<Item>(),
        source.items.capacity() * size_of::<Item>()
    );
    let t = Instant::now();
    source.request_types();
    assert_eq!(source.request.type_jobs.lock().unwrap().items.len(), 7);
    mark("request", t);
    let mut completed = Vec::new();
    let t = Instant::now();
    loop {
        match source.request.read_type_chunk(&mut completed, file_type) {
            TypeProgress::Ready(patch) => {
                tx.send(patch).unwrap();
                break;
            }
            TypeProgress::Idle => panic!("expected patch"),
            TypeProgress::Continue => {}
        }
    }
    mark("patch", t);
    let t = Instant::now();
    poll(&mut app);
    mark("apply", t);
    let source = app.folders.get_mut(&id).unwrap();
    assert!(
        source
            .items
            .iter()
            .all(|item| !item.details.kind.is_empty())
    );
    let t = Instant::now();
    for i in 0..48 {
        let wanted = source.items[i * 16..i * 16 + 48]
            .iter()
            .enumerate()
            .map(|(j, item)| (item.identity.clone(), i * 16 + j))
            .collect();
        source.set_viewport(Some((128, wanted)));
    }
    mark("scroll48", t);
    source.set_viewport(None);
    source.items = Vec::new();
    mark("after_clear", now);
    drop(app);
    mark("drop", now);
}

#[test]
#[ignore = "allocate a full thumbnail budget, run in a separate release test process"]
fn memory_probe_cache() {
    let now = Instant::now();
    mark("start", now);
    let mut cache = Cache::default();
    let mut rows: Vec<_> = (0..512)
        .map(|i| tests::item(&format!("file{i}.png")))
        .collect();
    for (i, item) in rows.iter_mut().enumerate() {
        let mut data = vec![255; 128 * 128 * 4];
        data[..8].copy_from_slice(&(i as u64).to_le_bytes());
        item.image = Some(crate::pane::image_pool::intern(Arc::new(assets::Pixels {
            width: 128,
            height: 128,
            data,
        })));
        cache.insert(item, 128);
        item.image = None;
    }
    let dirs = HashSet::from([Path::new(r"C:\test")]);
    let visible = rows
        .iter()
        .rev()
        .take(32)
        .map(|row| (&row.identity, 128))
        .collect();
    mark("fill", now);
    assert_eq!(cache.bytes, IMAGE_BYTES);
    let t = Instant::now();
    cache.trim(t, false, &dirs, &visible);
    cache.trim(t + COLD_AFTER, false, &dirs, &visible);
    mark("after_idle", t);
    let visible_bytes = 32 * 128 * 128 * 4;
    assert_eq!(cache.bytes, visible_bytes + IDLE_BYTES);
    eprintln!("MEM {}", cache.report());
    cache.trim(t + COLD_AFTER, true, &dirs, &visible);
    mark("after_pressure", t);
    assert_eq!(cache.bytes, visible_bytes);
    eprintln!("MEM {}", cache.report());
    cache.clear();
    assert_eq!(cache.bytes, 0);
    mark("after_clear", t);
}
