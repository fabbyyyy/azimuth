//! Internal metadata schema created in every Azimuth project database.

/// Current schema version stored in `_azimuth_meta`.
pub const SCHEMA_VERSION: i64 = 1;

/// Names of every internal table, in creation order.
pub const INTERNAL_TABLES: [&str; 10] = [
    "_azimuth_meta",
    "_azimuth_jobs",
    "_azimuth_datasets",
    "_azimuth_report_categories",
    "_azimuth_reports",
    "_azimuth_baseline_sets",
    "_azimuth_baseline_rules",
    "_azimuth_telecomlib",
    "_azimuth_query_history",
    "_azimuth_gis_layers",
];

/// Idempotent DDL. Every statement uses `IF NOT EXISTS` so it can run on each open.
pub const SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS _azimuth_meta (
    key         VARCHAR PRIMARY KEY,
    value       VARCHAR NOT NULL
);

CREATE TABLE IF NOT EXISTS _azimuth_jobs (
    id            VARCHAR PRIMARY KEY,
    job_type      VARCHAR NOT NULL,
    title         VARCHAR NOT NULL,
    status        VARCHAR NOT NULL,
    progress      DOUBLE  NOT NULL DEFAULT 0,
    message       VARCHAR,
    logs_json     VARCHAR NOT NULL DEFAULT '[]',
    started_at    TIMESTAMP,
    finished_at   TIMESTAMP,
    metadata_json VARCHAR NOT NULL DEFAULT '{}'
);

CREATE TABLE IF NOT EXISTS _azimuth_datasets (
    id                VARCHAR PRIMARY KEY,
    table_name        VARCHAR NOT NULL,
    mo_name           VARCHAR NOT NULL,
    vendor            VARCHAR,
    snapshot_tag      VARCHAR,
    row_count         BIGINT  NOT NULL DEFAULT 0,
    column_count      INTEGER NOT NULL DEFAULT 0,
    source_files_json VARCHAR NOT NULL DEFAULT '[]',
    imported_at       TIMESTAMP NOT NULL DEFAULT current_timestamp
);

CREATE TABLE IF NOT EXISTS _azimuth_report_categories (
    id          VARCHAR PRIMARY KEY,
    name        VARCHAR NOT NULL,
    parent_id   VARCHAR,
    sort_order  INTEGER NOT NULL DEFAULT 0,
    created_at  TIMESTAMP NOT NULL DEFAULT current_timestamp
);

CREATE TABLE IF NOT EXISTS _azimuth_reports (
    id           VARCHAR PRIMARY KEY,
    category_id  VARCHAR,
    name         VARCHAR NOT NULL,
    report_type  VARCHAR NOT NULL DEFAULT 'table',
    description  VARCHAR,
    sql_query    VARCHAR NOT NULL DEFAULT '',
    config_json  VARCHAR NOT NULL DEFAULT '{}',
    created_at   TIMESTAMP NOT NULL DEFAULT current_timestamp,
    updated_at   TIMESTAMP NOT NULL DEFAULT current_timestamp
);

CREATE TABLE IF NOT EXISTS _azimuth_baseline_sets (
    id           VARCHAR PRIMARY KEY,
    name         VARCHAR NOT NULL,
    vendor       VARCHAR,
    description  VARCHAR,
    created_at   TIMESTAMP NOT NULL DEFAULT current_timestamp
);

CREATE TABLE IF NOT EXISTS _azimuth_baseline_rules (
    id              VARCHAR PRIMARY KEY,
    set_id          VARCHAR NOT NULL,
    mo_name         VARCHAR NOT NULL,
    param_name      VARCHAR NOT NULL,
    operator        VARCHAR NOT NULL DEFAULT '=',
    expected_value  VARCHAR,
    severity        VARCHAR NOT NULL DEFAULT 'warning',
    filter_expr     VARCHAR,
    description     VARCHAR
);

CREATE TABLE IF NOT EXISTS _azimuth_telecomlib (
    id             VARCHAR PRIMARY KEY,
    vendor         VARCHAR,
    technology     VARCHAR,
    mo_name        VARCHAR NOT NULL,
    param_name     VARCHAR NOT NULL,
    data_type      VARCHAR,
    description    VARCHAR,
    valid_range    VARCHAR,
    default_value  VARCHAR,
    sample_values  VARCHAR,
    source         VARCHAR
);

CREATE TABLE IF NOT EXISTS _azimuth_query_history (
    id           VARCHAR PRIMARY KEY,
    sql_text     VARCHAR NOT NULL,
    executed_at  TIMESTAMP NOT NULL DEFAULT current_timestamp,
    duration_ms  BIGINT,
    row_count    BIGINT,
    status       VARCHAR NOT NULL DEFAULT 'ok',
    error_msg    VARCHAR
);

CREATE TABLE IF NOT EXISTS _azimuth_gis_layers (
    id            VARCHAR PRIMARY KEY,
    name          VARCHAR NOT NULL,
    source_type   VARCHAR NOT NULL,
    source_ref    VARCHAR,
    mapping_json  VARCHAR NOT NULL DEFAULT '{}',
    style_json    VARCHAR NOT NULL DEFAULT '{}',
    created_at    TIMESTAMP NOT NULL DEFAULT current_timestamp
);
"#;
