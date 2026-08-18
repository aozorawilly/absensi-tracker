use rusqlite::{params, Connection, Result};
use crate::models::ActivityRecord;
use uuid::Uuid;

pub struct OfflineActivityRow {
    pub uuid: String,
    pub record: ActivityRecord,
    pub keys_count: i32,
    pub clicks_count: i32,
    #[allow(dead_code)]
    pub status: String,
    #[allow(dead_code)]
    pub retry_count: i32,
}

pub fn insert_activity(
    conn: &Connection, 
    record: &ActivityRecord, 
    keys_count: i32, 
    clicks_count: i32
) -> Result<String> {
    let uuid = Uuid::new_v4().to_string();
    let created_at = chrono::Utc::now().timestamp();
    
    conn.execute(
        "INSERT INTO offline_activities (
            uuid, organization_member_id, project_id, activity_date, time_slot,
            starts_at, keyboard_seconds, mouse_seconds, active_seconds,
            tracked_seconds, duration_seconds, keys_count, clicks_count,
            client_type, status, created_at
        ) VALUES (
            ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, 'pending', ?15
        )",
        params![
            uuid,
            record.organization_member_id,
            record.project_id,
            record.activity_date,
            record.time_slot,
            record.starts_at,
            record.keyboard_seconds,
            record.mouse_seconds,
            record.active_seconds,
            record.tracked_seconds,
            record.duration_seconds,
            keys_count,
            clicks_count,
            record.client_type,
            created_at
        ],
    )?;
    
    Ok(uuid)
}

pub fn get_pending_batch(conn: &Connection, limit: i32) -> Result<Vec<OfflineActivityRow>> {
    let now = chrono::Utc::now().timestamp();
    
    let mut stmt = conn.prepare(
        "SELECT uuid, organization_member_id, project_id, activity_date, time_slot,
                starts_at, keyboard_seconds, mouse_seconds, active_seconds,
                tracked_seconds, duration_seconds, keys_count, clicks_count,
                client_type, status, retry_count
         FROM offline_activities
         WHERE status = 'pending' AND (next_retry IS NULL OR next_retry <= ?1)
         ORDER BY created_at ASC
         LIMIT ?2"
    )?;
    
    let rows = stmt.query_map(params![now, limit], |row| {
        Ok(OfflineActivityRow {
            uuid: row.get(0)?,
            record: ActivityRecord {
                id: None,
                organization_member_id: row.get(1)?,
                project_id: row.get(2)?,
                activity_date: row.get(3)?,
                time_slot: row.get(4)?,
                starts_at: row.get(5)?,
                keyboard_seconds: row.get(6)?,
                mouse_seconds: row.get(7)?,
                active_seconds: row.get(8)?,
                tracked_seconds: row.get(9)?,
                duration_seconds: row.get(10)?,
                client_type: row.get(13)?,
            },
            keys_count: row.get(11)?,
            clicks_count: row.get(12)?,
            status: row.get(14)?,
            retry_count: row.get(15)?,
        })
    })?;
    
    let mut res = Vec::new();
    for r in rows {
        res.push(r?);
    }
    
    Ok(res)
}

pub fn mark_uploading(conn: &Connection, uuids: &[String]) -> Result<()> {
    if uuids.is_empty() { return Ok(()); }
    
    let placeholders: Vec<String> = uuids.iter().map(|_| "?".to_string()).collect();
    let sql = format!(
        "UPDATE offline_activities SET status = 'uploading' WHERE uuid IN ({})",
        placeholders.join(",")
    );
    
    let mut stmt = conn.prepare(&sql)?;
    stmt.execute(rusqlite::params_from_iter(uuids))?;
    Ok(())
}

pub fn mark_synced(conn: &Connection, uuids: &[String]) -> Result<()> {
    if uuids.is_empty() { return Ok(()); }
    
    let placeholders: Vec<String> = uuids.iter().map(|_| "?".to_string()).collect();
    let sql = format!(
        "UPDATE offline_activities SET status = 'synced' WHERE uuid IN ({})",
        placeholders.join(",")
    );
    
    let mut stmt = conn.prepare(&sql)?;
    stmt.execute(rusqlite::params_from_iter(uuids))?;
    Ok(())
}

pub fn record_failure(conn: &Connection, uuids: &[String], error_msg: &str, is_fatal: bool) -> Result<()> {
    if uuids.is_empty() { return Ok(()); }
    
    // Using transaction for safe multiple updates
    let tx = conn.unchecked_transaction()?;
    
    let now = chrono::Utc::now().timestamp();
    
    for uuid in uuids {
        if is_fatal {
            // Unrecoverable error (401, 403, etc), better discard or mark abandoned
            let _ = tx.execute(
                "UPDATE offline_activities SET status = 'abandoned', last_error = ?1 WHERE uuid = ?2",
                params![error_msg, uuid]
            );
        } else {
            // Retriable (exponential backoff)
            // Need to get current retry_count
            let retry_count: i32 = tx.query_row(
                "SELECT retry_count FROM offline_activities WHERE uuid = ?1", 
                params![uuid], 
                |row| row.get(0)
            ).unwrap_or(0);
            
            // Jitter: random 1 to 3 seconds base + 2^retry * 10
            let jitter: i32 = 1 + (rand::random::<i32>().abs() % 3);
            let backoff: i32 = (1 << retry_count.min(10)) * 10; 
            let next_retry = now + (backoff + jitter) as i64;
            
            let status = if retry_count >= 10 { "dead_letter" } else { "pending" };
            
            let _ = tx.execute(
                "UPDATE offline_activities 
                 SET status = ?1, retry_count = retry_count + 1, last_error = ?2, next_retry = ?3 
                 WHERE uuid = ?4",
                params![status, error_msg, next_retry, uuid]
            );
        }
    }
    
    tx.commit()?;
    Ok(())
}

pub fn cleanup_synced(conn: &Connection) -> Result<usize> {
    let count = conn.execute("DELETE FROM offline_activities WHERE status = 'synced'", [])?;
    Ok(count)
}
