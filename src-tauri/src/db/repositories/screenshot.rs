use rusqlite::{params, Connection, Result};
use crate::models::ScreenshotRecord;
use crate::persistence::OfflineScreenshot;
use uuid::Uuid;

pub struct OfflineScreenshotMeta {
    pub uuid: String,
    pub record: ScreenshotRecord,
    #[allow(dead_code)]
    pub status: String,
    #[allow(dead_code)]
    pub retry_count: i32,
}

pub fn insert_screenshot(conn: &Connection, shot: OfflineScreenshot, activity_uuid: Option<String>) -> Result<String> {
    let uuid = Uuid::new_v4().to_string();
    let created_at = chrono::Utc::now().timestamp();
    let meta = shot.metadata;
    
    let tx = conn.unchecked_transaction()?;
    
    // 1. Insert Metadata
    let _ = tx.execute(
        "INSERT INTO offline_screenshots (
            uuid, organization_member_id, project_id, task_id, activity_id,
            screenshot_date, time_slot, recorded_at, screen_number, base_name,
            status, created_at
        ) VALUES (
            ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'pending', ?11
        )",
        params![
            uuid,
            meta.organization_member_id,
            meta.project_id,
            meta.task_id,
            activity_uuid, // fallback to link to activity if necessary
            meta.screenshot_date,
            meta.time_slot,
            meta.recorded_at,
            meta.screen_number,
            shot.base_name,
            created_at
        ]
    )?;
    
    let encrypted_data = match crate::crypto::encrypt_blob(&shot.data) {
        Ok(enc) => enc,
        Err(e) => {
            crate::logging::log_event(&format!("Failed to encrypt screenshot: {}", e));
            shot.data // fallback to plain if encryption fails
        }
    };
    
    // 2. Insert BLOB payload in separate table to keep main table fast
    let _ = tx.execute(
        "INSERT INTO offline_screenshot_blobs (screenshot_uuid, blob_data) VALUES (?1, ?2)",
        params![uuid, encrypted_data]
    )?;
    
    tx.commit()?;
    Ok(uuid)
}

// Memory friendly: does not load BLOBs!
pub fn get_pending_metadata(conn: &Connection, limit: i32) -> Result<Vec<OfflineScreenshotMeta>> {
    let now = chrono::Utc::now().timestamp();
    
    let mut stmt = conn.prepare(
        "SELECT uuid, organization_member_id, project_id, task_id, activity_id,
                screenshot_date, time_slot, recorded_at, screen_number, base_name,
                status, retry_count
         FROM offline_screenshots
         WHERE status = 'pending' AND (next_retry IS NULL OR next_retry <= ?1)
         ORDER BY created_at ASC
         LIMIT ?2"
    )?;
    
    let rows = stmt.query_map(params![now, limit], |row| {
        let uuid: String = row.get(0)?;
        let member: i64 = row.get(1)?;
        let proj: Option<i64> = row.get(2)?;
        let task: Option<i64> = row.get(3)?;
        
        Ok(OfflineScreenshotMeta {
            uuid,
            record: ScreenshotRecord {
                id: None,
                organization_member_id: member,
                project_id: proj,
                task_id: task,
                activity_id: None,
                screenshot_date: row.get(5)?,
                time_slot: row.get(6)?,
                recorded_at: row.get(7)?,
                screen_number: row.get(8)?,
                full_url: String::new(),
                thumb_url: String::new(),
            },
            status: row.get(10)?,
            retry_count: row.get(11)?,
        })
    })?;
    
    let mut res = Vec::new();
    for r in rows {
        res.push(r?);
    }
    
    Ok(res)
}

// Call this ONLY when initiating upload for ONE specific UUID
pub fn get_blob_and_mark_uploading(conn: &Connection, uuid: &str) -> Result<Vec<u8>> {
    let tx = conn.unchecked_transaction()?;
    
    let blob: Vec<u8> = tx.query_row(
        "SELECT blob_data FROM offline_screenshot_blobs WHERE screenshot_uuid = ?1",
        params![uuid],
        |row| row.get(0)
    )?;
    
    let _ = tx.execute(
        "UPDATE offline_screenshots SET status = 'uploading' WHERE uuid = ?1",
        params![uuid]
    );
    
    tx.commit()?;
    
    let decrypted_blob = match crate::crypto::decrypt_blob(&blob) {
        Ok(dec) => dec,
        Err(_) => blob, // Fallback if it wasn't encrypted or decryption fails
    };
    
    Ok(decrypted_blob)
}

pub fn update_status(conn: &Connection, uuid: &str, new_status: &str, error_msg: Option<&str>, is_fatal: bool) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    let now = chrono::Utc::now().timestamp();
    
    if new_status == "synced" {
        let _ = tx.execute("UPDATE offline_screenshots SET status = 'synced' WHERE uuid = ?1", params![uuid]);
    } else if new_status == "failed" {
        if is_fatal {
            let _ = tx.execute(
                "UPDATE offline_screenshots SET status = 'abandoned', last_error = ?1 WHERE uuid = ?2",
                params![error_msg, uuid]
            );
        } else {
            let retry_count: i32 = tx.query_row(
                "SELECT retry_count FROM offline_screenshots WHERE uuid = ?1", 
                params![uuid], 
                |row| row.get(0)
            ).unwrap_or(0);
            
            let jitter: i32 = 1 + (rand::random::<i32>().abs() % 3);
            let backoff: i32 = (1 << retry_count.min(10)) * 10; 
            let next_retry = now + (backoff + jitter) as i64;
            let stat = if retry_count >= 10 { "dead_letter" } else { "pending" };
            
            let _ = tx.execute(
                "UPDATE offline_screenshots 
                 SET status = ?1, retry_count = retry_count + 1, last_error = ?2, next_retry = ?3 
                 WHERE uuid = ?4",
                params![stat, error_msg, next_retry, uuid]
            );
        }
    }
    
    tx.commit()?;
    Ok(())
}

pub fn cleanup_synced(conn: &Connection) -> Result<usize> {
    let count = conn.execute("DELETE FROM offline_screenshots WHERE status = 'synced'", [])?;
    Ok(count)
}
