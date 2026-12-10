use std::sync::Arc;
use std::time::Duration;

use azimuth_engine::schema::INTERNAL_TABLES;
use azimuth_engine::{
    EngineError, JobEventKind, JobManager, JobStatus, ProgressUpdate, WorkspaceManager,
};
use azimuth_parsers::{OutputConfig, OutputPreset};
use serde_json::json;
use tempfile::TempDir;

fn workspace() -> (TempDir, WorkspaceManager) {
    let dir = tempfile::tempdir().unwrap();
    let ws = WorkspaceManager::new(dir.path().join("config")).unwrap();
    (dir, ws)
}

fn count(ws: &WorkspaceManager, sql: &str) -> i64 {
    ws.with_conn(|c| Ok(c.query_row(sql, [], |r| r.get::<_, i64>(0))?))
        .unwrap()
}

// ---------------------------------------------------------------------------
// Workspace & projects
// ---------------------------------------------------------------------------

#[test]
fn create_project_activates_and_records_recent() {
    let (dir, ws) = workspace();
    assert!(ws.get_active_project().is_none());

    let info = ws
        .create_project(
            dir.path().join("projects/north_region"),
            Some("North Region"),
        )
        .unwrap();
    assert_eq!(info.name, "North Region");
    assert!(info.path.ends_with("north_region.duckdb"));
    assert!(info.path.is_file());
    assert_eq!(info.schema_version, 1);
    assert!(info.created_at.is_some());

    let active = ws.get_active_project().unwrap();
    assert_eq!(active.path, info.path);
    assert!(active.size_bytes > 0);

    let recent = ws.list_recent_projects();
    assert_eq!(recent.len(), 1);
    assert_eq!(recent[0].name, "North Region");
    assert!(recent[0].exists);
    assert!(ws.metadata_path().is_file());

    // A fresh manager on the same config dir sees the persisted recent list.
    let ws2 = WorkspaceManager::new(ws.config_dir()).unwrap();
    assert_eq!(ws2.list_recent_projects()[0].path, info.path);
}

#[test]
fn project_errors_are_reported() {
    let (dir, ws) = workspace();
    assert!(matches!(
        ws.with_conn(|_| Ok(())),
        Err(EngineError::NoActiveProject)
    ));
    assert!(matches!(
        ws.open_project(dir.path().join("missing.duckdb")),
        Err(EngineError::ProjectNotFound(_))
    ));
    let p = dir.path().join("dup.duckdb");
    ws.create_project(&p, None).unwrap();
    assert!(matches!(
        ws.create_project(&p, None),
        Err(EngineError::ProjectExists(_))
    ));
    ws.close_project().unwrap();
    assert!(ws.get_active_project().is_none());
    assert!(matches!(
        ws.with_conn(|_| Ok(())),
        Err(EngineError::NoActiveProject)
    ));
}

#[test]
fn open_existing_project_and_recent_ordering() {
    let (dir, ws) = workspace();
    let a = ws.create_project(dir.path().join("a"), None).unwrap();
    let b = ws.create_project(dir.path().join("b"), None).unwrap();
    assert_eq!(ws.list_recent_projects()[0].path, b.path);

    let reopened = ws.open_project(&a.path).unwrap();
    assert_eq!(reopened.name, "a");
    let recent = ws.list_recent_projects();
    assert_eq!(recent.len(), 2);
    assert_eq!(recent[0].path, a.path);
    assert_eq!(recent[1].path, b.path);
}

#[test]
fn schema_initialization_is_complete_and_idempotent() {
    let (dir, ws) = workspace();
    let info = ws.create_project(dir.path().join("schema"), None).unwrap();

    for table in INTERNAL_TABLES {
        let n = count(
            &ws,
            &format!("SELECT count(*) FROM information_schema.tables WHERE table_name = '{table}'"),
        );
        assert_eq!(n, 1, "missing internal table {table}");
    }

    // Spot-check column layout of a few tables.
    let job_cols = count(
        &ws,
        "SELECT count(*) FROM information_schema.columns WHERE table_name = '_azimuth_jobs'
           AND column_name IN ('id','job_type','title','status','progress','message','logs_json','started_at','finished_at','metadata_json')",
    );
    assert_eq!(job_cols, 10);
    let lib_cols = count(
        &ws,
        "SELECT count(*) FROM information_schema.columns WHERE table_name = '_azimuth_telecomlib'",
    );
    assert_eq!(lib_cols, 11);

    // Seed data, then reopen: schema init must not wipe or duplicate anything.
    ws.with_conn(|c| {
        c.execute_batch(
            "INSERT INTO _azimuth_report_categories (id, name, sort_order) VALUES ('c1', 'KPIs', 1);",
        )?;
        Ok(())
    })
    .unwrap();
    ws.close_project().unwrap();
    ws.open_project(&info.path).unwrap();
    ws.close_project().unwrap();
    ws.open_project(&info.path).unwrap();

    assert_eq!(
        count(&ws, "SELECT count(*) FROM _azimuth_report_categories"),
        1
    );
    assert_eq!(
        count(
            &ws,
            "SELECT count(*) FROM _azimuth_meta WHERE key = 'schema_version'"
        ),
        1
    );
    assert_eq!(ws.get_active_project().unwrap().schema_version, 1);
}

// ---------------------------------------------------------------------------
// Output presets
// ---------------------------------------------------------------------------

#[test]
fn output_presets_persist_update_and_delete() {
    let (_dir, ws) = workspace();
    let builtins = ws.list_output_presets();
    assert_eq!(builtins.len(), OutputPreset::ALL.len());
    assert!(builtins.iter().all(|p| p.builtin));

    let cfg = OutputConfig {
        delimiter: ';',
        utf8_bom: true,
        include_mos: vec!["EUtranCell*".into()],
        ..Default::default()
    };
    let saved = ws
        .save_output_preset("LTE cells", Some("Semicolon export"), cfg.clone())
        .unwrap();
    assert!(!saved.builtin);
    assert_eq!(ws.list_output_presets().len(), OutputPreset::ALL.len() + 1);

    // Same name (case-insensitive) updates in place and keeps the id.
    let updated = ws
        .save_output_preset(
            "lte CELLS",
            None,
            OutputConfig {
                delimiter: '|',
                ..cfg
            },
        )
        .unwrap();
    assert_eq!(updated.id, saved.id);
    assert_eq!(updated.config.delimiter, '|');
    assert_eq!(ws.list_output_presets().len(), OutputPreset::ALL.len() + 1);

    // Persisted across managers.
    let ws2 = WorkspaceManager::new(ws.config_dir()).unwrap();
    let reloaded = ws2.get_output_preset(&saved.id).unwrap();
    assert_eq!(reloaded.config.delimiter, '|');

    // Invalid configs and names are rejected.
    assert!(ws
        .save_output_preset(
            "bad",
            None,
            OutputConfig {
                delimiter: '"',
                ..Default::default()
            }
        )
        .is_err());
    assert!(ws
        .save_output_preset("  ", None, OutputConfig::default())
        .is_err());

    // Built-ins cannot be deleted; unknown ids error; custom ones can.
    assert!(ws.delete_output_preset(&builtins[0].id).is_err());
    assert!(matches!(
        ws.delete_output_preset("nope"),
        Err(EngineError::PresetNotFound(_))
    ));
    ws.delete_output_preset(&saved.id).unwrap();
    assert_eq!(ws.list_output_presets().len(), OutputPreset::ALL.len());
    let ws3 = WorkspaceManager::new(ws.config_dir()).unwrap();
    assert_eq!(ws3.list_output_presets().len(), OutputPreset::ALL.len());
}

// ---------------------------------------------------------------------------
// Suspend / reopen for external processes
// ---------------------------------------------------------------------------

#[test]
fn suspend_releases_file_and_reopens() {
    let (dir, ws) = workspace();
    ws.create_project(dir.path().join("ext"), None).unwrap();
    ws.with_conn(|c| {
        c.execute_batch("CREATE TABLE cells (name VARCHAR); INSERT INTO cells VALUES ('A');")?;
        Ok(())
    })
    .unwrap();

    let result = ws
        .suspend_for_external(|path| {
            // While suspended the managed connection is unavailable...
            assert!(ws.is_suspended());
            assert!(ws.get_active_project().unwrap().suspended);
            assert!(matches!(
                ws.with_conn(|_| Ok(())),
                Err(EngineError::ConnectionSuspended)
            ));
            assert!(matches!(
                ws.suspend_for_external(|_| ()),
                Err(EngineError::ConnectionSuspended)
            ));
            assert!(matches!(
                ws.close_project(),
                Err(EngineError::ConnectionSuspended)
            ));
            // ...and an "external" client can open and write the same file.
            let ext = duckdb::Connection::open(path).unwrap();
            ext.execute_batch("INSERT INTO cells VALUES ('B'); CHECKPOINT;")
                .unwrap();
            drop(ext);
            42
        })
        .unwrap();
    assert_eq!(result, 42);
    assert!(!ws.is_suspended());
    assert_eq!(count(&ws, "SELECT count(*) FROM cells"), 2);
}

#[test]
fn suspend_reopens_even_if_closure_panics() {
    let (dir, ws) = workspace();
    ws.create_project(dir.path().join("panic"), None).unwrap();
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        ws.suspend_for_external(|_| panic!("script crashed"))
    }));
    assert!(outcome.is_err());
    assert!(!ws.is_suspended());
    assert_eq!(count(&ws, "SELECT 1"), 1);
}

#[test]
fn suspend_without_project_errors() {
    let (_dir, ws) = workspace();
    assert!(matches!(
        ws.suspend_for_external(|_| ()),
        Err(EngineError::NoActiveProject)
    ));
}

// ---------------------------------------------------------------------------
// Jobs
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn job_runs_reports_progress_and_persists() {
    let (dir, ws) = workspace();
    ws.create_project(dir.path().join("jobs"), None).unwrap();
    let ws = Arc::new(ws);

    let jobs = JobManager::new().with_progress_interval(Duration::ZERO);
    jobs.set_workspace(Some(ws.clone()));
    let mut rx = jobs.subscribe();

    let handle = jobs
        .spawn_job(
            "parse",
            "Parse sample dump",
            json!({"vendor": "huawei_cfg_mml"}),
            |ctx| {
                let total = 4u64;
                for i in 1..=total {
                    ctx.check_cancelled()?;
                    ctx.update(ProgressUpdate {
                        current_file: Some(format!("file_{i}.txt")),
                        processed_items: Some(i),
                        total_items: Some(total),
                        processed_bytes: Some(i * 1024 * 1024),
                        total_bytes: Some(total * 1024 * 1024),
                        ..Default::default()
                    });
                    ctx.info(format!("parsed file_{i}.txt"));
                    std::thread::sleep(Duration::from_millis(5));
                }
                ctx.set_metadata("mos", json!(12));
                Ok(json!({"rows": 1000}))
            },
        )
        .unwrap();
    let id = handle.id.clone();
    let info = handle.wait().await.unwrap();

    assert_eq!(info.status, JobStatus::Completed);
    assert_eq!(info.progress, 100.0);
    assert_eq!(info.processed_items, 4);
    assert_eq!(info.current_file.as_deref(), Some("file_4.txt"));
    assert_eq!(info.result, Some(json!({"rows": 1000})));
    assert_eq!(info.metadata["mos"], json!(12));
    assert!(info.started_at.is_some() && info.finished_at.is_some());
    assert!(info.logs.iter().any(|l| l.message == "parsed file_2.txt"));

    // Events: created -> started -> progress... -> completed, all for our job.
    let mut kinds = Vec::new();
    let mut progresses = Vec::new();
    while let Ok(ev) = rx.try_recv() {
        assert_eq!(ev.job_id, id);
        if ev.kind == JobEventKind::Progress {
            progresses.push(ev.progress);
            assert!(ev.speed_mb_s >= 0.0);
        }
        kinds.push(ev.kind);
    }
    assert_eq!(kinds.first(), Some(&JobEventKind::Created));
    assert_eq!(kinds.get(1), Some(&JobEventKind::Started));
    assert_eq!(kinds.last(), Some(&JobEventKind::Completed));
    assert!(kinds.contains(&JobEventKind::Log));
    assert_eq!(progresses, vec![25.0, 50.0, 75.0, 100.0]);

    // In-memory listing and lookup.
    assert_eq!(jobs.list_jobs().len(), 1);
    assert_eq!(jobs.get_job(&id).unwrap().status, JobStatus::Completed);
    assert!(!jobs.cancel_job(&id).unwrap());
    assert!(matches!(
        jobs.get_job("nope"),
        Err(EngineError::JobNotFound(_))
    ));

    // Persisted into _azimuth_jobs.
    let history = ws.list_job_history(10).unwrap();
    assert_eq!(history.len(), 1);
    let rec = &history[0];
    assert_eq!(rec.id, id);
    assert_eq!(rec.status, JobStatus::Completed);
    assert_eq!(rec.job_type, "parse");
    assert_eq!(rec.processed_items, 4);
    assert_eq!(rec.metadata["vendor"], json!("huawei_cfg_mml"));
    assert_eq!(rec.result, Some(json!({"rows": 1000})));
    assert!(!rec.logs.is_empty());

    assert_eq!(jobs.clear_finished(), 1);
    assert!(jobs.list_jobs().is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn job_can_be_cancelled() {
    let (dir, ws) = workspace();
    ws.create_project(dir.path().join("cancel"), None).unwrap();
    let ws = Arc::new(ws);
    let jobs = JobManager::new();
    jobs.set_workspace(Some(ws.clone()));
    let mut rx = jobs.subscribe();

    let handle = jobs
        .spawn_job("parse", "Long running", json!({}), |ctx| {
            let token = ctx.cancel_token();
            for i in 0..1000 {
                if token.load(std::sync::atomic::Ordering::Relaxed) {
                    return Err(EngineError::Cancelled);
                }
                ctx.set_progress(i as f64 / 10.0, format!("step {i}"));
                std::thread::sleep(Duration::from_millis(5));
            }
            Ok(json!(null))
        })
        .unwrap();

    // Wait until the job is running, then cancel it.
    loop {
        let ev = tokio::time::timeout(Duration::from_secs(5), rx.recv())
            .await
            .expect("job never started")
            .unwrap();
        if ev.kind == JobEventKind::Started {
            break;
        }
    }
    assert_eq!(jobs.active_count(), 1);
    assert!(jobs.cancel_job(&handle.id).unwrap());
    assert!(
        jobs.cancel_job(&handle.id).unwrap(),
        "second cancel is idempotent"
    );

    let info = tokio::time::timeout(Duration::from_secs(5), handle.wait())
        .await
        .expect("job did not stop after cancel")
        .unwrap();
    assert_eq!(info.status, JobStatus::Cancelled);
    assert!(info.cancel_requested);
    assert!(info.progress < 100.0);
    assert_eq!(jobs.active_count(), 0);

    let mut saw_cancel_requested = false;
    let mut last = None;
    while let Ok(ev) = rx.try_recv() {
        saw_cancel_requested |= ev.kind == JobEventKind::CancelRequested;
        last = Some(ev.kind);
    }
    assert!(saw_cancel_requested);
    assert_eq!(last, Some(JobEventKind::Cancelled));

    let history = ws.list_job_history(10).unwrap();
    assert_eq!(history[0].status, JobStatus::Cancelled);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn failing_and_panicking_jobs_are_reported() {
    let jobs = JobManager::new();

    let failed = jobs
        .spawn_job("convert", "Broken", json!({}), |_| {
            Err(EngineError::InvalidInput("bad header".into()))
        })
        .unwrap()
        .wait()
        .await
        .unwrap();
    assert_eq!(failed.status, JobStatus::Failed);
    assert!(failed.error.as_deref().unwrap().contains("bad header"));

    let panicked = jobs
        .spawn_job("convert", "Panics", json!({}), |_| panic!("boom"))
        .unwrap()
        .wait()
        .await
        .unwrap();
    assert_eq!(panicked.status, JobStatus::Failed);
    assert!(panicked.error.as_deref().unwrap().contains("boom"));

    // No workspace attached: nothing to persist, but jobs still tracked.
    assert_eq!(jobs.list_jobs().len(), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn async_jobs_run_and_cancel() {
    let jobs = JobManager::new();

    let done = jobs
        .spawn_async_job("query", "Async ok", json!({}), |ctx| async move {
            ctx.set_progress(50.0, "halfway");
            tokio::time::sleep(Duration::from_millis(10)).await;
            Ok(json!("done"))
        })
        .unwrap()
        .wait()
        .await
        .unwrap();
    assert_eq!(done.status, JobStatus::Completed);
    assert_eq!(done.result, Some(json!("done")));

    let handle = jobs
        .spawn_async_job("query", "Async cancel", json!({}), |ctx| async move {
            loop {
                ctx.check_cancelled()?;
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .unwrap();
    tokio::time::sleep(Duration::from_millis(30)).await;
    jobs.cancel_job(&handle.id).unwrap();
    let info = tokio::time::timeout(Duration::from_secs(5), handle.wait())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(info.status, JobStatus::Cancelled);
}

#[test]
fn spawning_without_runtime_errors() {
    let jobs = JobManager::new();
    let err = jobs
        .spawn_job("x", "no runtime", json!({}), |_| Ok(json!(null)))
        .unwrap_err();
    assert!(matches!(err, EngineError::NoRuntime));
}
