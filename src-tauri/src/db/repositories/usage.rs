use rusqlite::{params, Connection, Result};
use crate::models::{AppUsageLog, UrlUsageLog};
use uuid::Uuid;

#[derive(Debug)]
pub enum OfflineUsageRecord {
    App(AppUsageLog),
    Url(UrlUsageLog),
}

pub struct OfflineUsageRow {
    pub uuid: String,
    pub record: OfflineUsageRecord,
    #[allow(dead_code)]
    pub status: String,
    #[allow(dead_code)]
    pub retry_count: i32,
}

pub fn insert_app_usage(conn: &Connection, log: &AppUsageLog, recorded_at: &str) -> Result<String> {
    let uuid = Uuid::new_v4().to_string();
    let created_at = chrono::Utc::now().timestamp();
    
    conn.execute(
        "INSERT INTO offline_usage (
            uuid, usage_type, organization_member_id, project_id,
            name_or_domain, title_or_url, time_spent_seconds, sessions_added,
            usage_date, recorded_at, status, created_at
        ) VALUES (
            ?1, 'app', ?2, ?3, ?4, NULL, ?5, ?6, ?7, ?8, 'pending', ?9
        )",
        params![
            uuid,
            log.organization_member_id,
            log.project_id,
            log.app_name,
            log.time_spent_seconds,
            log.sessions_added,
            log.usage_date,
            recorded_at,
            created_at
        ],
    )?;
    
    Ok(uuid)
}

pub fn insert_url_usage(conn: &Connection, log: &UrlUsageLog, recorded_at: &str) -> Result<String> {
    let uuid = Uuid::new_v4().to_string();
    let created_at = chrono::Utc::now().timestamp();
    
    conn.execute(
        "INSERT INTO offline_usage (
            uuid, usage_type, organization_member_id, project_id,
            name_or_domain, title_or_url, time_spent_seconds, sessions_added,
            usage_date, recorded_at, status, created_at
        ) VALUES (
            ?1, 'url', ?2, ?3, ?4, ?5, ?6, 0, ?7, ?8, 'pending', ?9
        )",
        params![
            uuid,
            log.organization_member_id,
            log.project_id,
            log.domain,
            log.url, // using title_or_url for full url basically
            log.time_spent_seconds,
            log.usage_date,
            recorded_at,
            created_at
        ],
    )?;
    
    Ok(uuid)
}

pub fn get_pending_batch(conn: &Connection, limit: i32) -> Result<Vec<OfflineUsageRow>> {
    let now = chrono::Utc::now().timestamp();
    
    let mut stmt = conn.prepare(
        "SELECT uuid, usage_type, organization_member_id, project_id,
                name_or_domain, title_or_url, time_spent_seconds, sessions_added,
                usage_date, recorded_at, status, retry_count
         FROM offline_usage
         WHERE status = 'pending' AND (next_retry IS NULL OR next_retry <= ?1)
         ORDER BY created_at ASC
         LIMIT ?2"
    )?;
    
    let rows = stmt.query_map(params![now, limit], |row| {
        let uuid: String = row.get(0)?;
        let usage_type: String = row.get(1)?;
        let member_id: i64 = row.get(2)?;
        let project_id: Option<i64> = row.get(3)?;
        let status: String = row.get(10)?;
        let retry_count: i32 = row.get(11)?;
        
        let record = if usage_type == "app" {
            OfflineUsageRecord::App(AppUsageLog {
                id: None,
                organization_member_id: member_id,
                app_name: row.get(4)?,
                time_spent_seconds: row.get(6)?,
                sessions_added: row.get(7)?,
                usage_date: row.get(8)?,
                project_id,
            })
        } else {
            OfflineUsageRecord::Url(UrlUsageLog {
                id: None,
                organization_member_id: member_id,
                domain: row.get(4)?,
                url: row.get(5)?,
                title: "".to_string(), // we might not persist it fully offline unless needed
                time_spent_seconds: row.get(6)?,
                usage_date: row.get(8)?,
                project_id,
            })
        };
        
        Ok(OfflineUsageRow {
            uuid, record, status, retry_count
        })
    })?;
    
    let mut res = Vec::new();
    for r in rows {
        res.push(r?);
    }
    
    Ok(res)
}

pub fn mark_uploading_synced_failure(conn: &Connection, uuids: &[String], new_status: &str, error_msg: Option<&str>, is_fatal: bool) -> Result<()> {
    if uuids.is_empty() { return Ok(()); }
    let tx = conn.unchecked_transaction()?;
    
    let now = chrono::Utc::now().timestamp();
    
    for uuid in uuids {
        if new_status == "uploading" || new_status == "synced" {
            let _ = tx.execute(
                "UPDATE offline_usage SET status = ?1 WHERE uuid = ?2",
                params![new_status, uuid]
            );
        } else if new_status == "failed" {
            if is_fatal {
                let _ = tx.execute(
                    "UPDATE offline_usage SET status = 'abandoned', last_error = ?1 WHERE uuid = ?2",
                    params![error_msg, uuid]
                );
            } else {
                let retry_count: i32 = tx.query_row(
                    "SELECT retry_count FROM offline_usage WHERE uuid = ?1", 
                    params![uuid], 
                    |row| row.get(0)
                ).unwrap_or(0);
                
                let jitter: i32 = 1 + (rand::random::<i32>().abs() % 3);
                let backoff: i32 = (1 << retry_count.min(10)) * 10; 
                let next_retry = now + (backoff + jitter) as i64;
                let stat = if retry_count >= 10 { "dead_letter" } else { "pending" };
                
                let _ = tx.execute(
                    "UPDATE offline_usage 
                     SET status = ?1, retry_count = retry_count + 1, last_error = ?2, next_retry = ?3 
                     WHERE uuid = ?4",
                    params![stat, error_msg, next_retry, uuid]
                );
            }
        }
    }
    tx.commit()?;
    Ok(())
}

pub fn cleanup_synced(conn: &Connection) -> Result<usize> {
    let count = conn.execute("DELETE FROM offline_usage WHERE status = 'synced'", [])?;
    Ok(count)
}
