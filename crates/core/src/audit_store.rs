use crate::{
    audit::{Job, State},
    projects, AppError, Store,
};
use rusqlite::{params, Connection, Transaction, TransactionBehavior};

fn persistent_json(job: &Job) -> Result<String, AppError> {
    let mut copy = job.clone();
    copy.plan.exclusions.clear();
    Ok(serde_json::to_string(&copy)?)
}

fn jobs(conn: &Connection, sql: &str) -> Result<Vec<Job>, AppError> {
    let mut stmt = conn.prepare(sql)?;
    let mut rows = stmt.query([])?;
    let mut jobs = Vec::new();
    while let Some(row) = rows.next()? {
        jobs.push(serde_json::from_str(&row.get::<_, String>(0)?)?);
    }
    Ok(jobs)
}

fn terminal(state: State) -> bool {
    !matches!(state, State::Queued | State::Running | State::Cancelling)
}

fn save(tx: &Transaction<'_>, job: &Job) -> Result<(), AppError> {
    let terminal = terminal(job.state);
    let id: i64 = tx.query_row(
        "UPDATE audits SET job_json=?1, status=json_extract(?1,'$.state'),
            finished_at=CASE WHEN ?2 THEN CURRENT_TIMESTAMP END
         WHERE public_id=?3 AND project_id=?4 AND finished_at IS NULL RETURNING id",
        params![persistent_json(job)?, terminal, job.id, job.plan.project_id],
        |row| row.get(0),
    )?;
    if terminal {
        let mut insert = tx.prepare("INSERT INTO metrics(audit_id,name,value) VALUES(?1,?2,?3)")?;
        for outcome in &job.results {
            let mut metric = |name: &str, value: u64| {
                insert.execute(params![
                    id,
                    format!("{}.{name}", outcome.engine),
                    value as f64
                ])
            };
            metric("elapsed_ms", outcome.elapsed_ms)?;
            metric("passed", outcome.passed.into())?;
            for (name, value) in &outcome.metrics {
                metric(name, *value)?;
            }
        }
    }
    Ok(())
}

impl Store {
    pub fn review_finding(
        &self,
        job_id: &str,
        engine: &str,
        id: &str,
        review: Option<crate::audit::Review>,
    ) -> Result<Job, AppError> {
        if !matches!(engine, "secrets" | "gitHistory") {
            return Err(AppError::Missing);
        }
        let mut conn = self.connection()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let json: String = tx.query_row(
            "SELECT job_json FROM audits WHERE public_id=?1 AND finished_at IS NOT NULL",
            [job_id],
            |row| row.get(0),
        )?;
        let mut job: Job = serde_json::from_str(&json)?;
        let finding = job
            .results
            .iter_mut()
            .find(|r| r.engine == engine)
            .and_then(|r| r.findings.iter_mut().find(|f| f.id == id))
            .ok_or(AppError::Missing)?;
        finding.review = review;
        tx.execute(
            "UPDATE audits SET job_json=?1 WHERE public_id=?2",
            params![persistent_json(&job)?, job_id],
        )?;
        tx.commit()?;
        Ok(job)
    }

    pub(crate) fn create_audit(&self, job: &Job) -> Result<(), AppError> {
        let mut conn = self.connection()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if projects::registered_path(&tx, job.plan.project_id)? != job.plan.path {
            return Err(AppError::Path);
        }
        tx.execute(
            "INSERT INTO audits(project_id,public_id,job_json,status)
             VALUES(?1,?2,?3,json_extract(?3,'$.state'))",
            params![job.plan.project_id, job.id, persistent_json(job)?],
        )?;
        if terminal(job.state) {
            save(&tx, job)?;
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn save_audit(&self, job: &Job) -> Result<(), AppError> {
        let mut conn = self.connection()?;
        let tx = conn.transaction()?;
        save(&tx, job)?;
        tx.commit()?;
        Ok(())
    }

    pub fn list_audits(&self) -> Result<Vec<Job>, AppError> {
        jobs(
            &*self.connection()?,
            "SELECT job_json FROM (
                SELECT id, job_json FROM active_audits
                UNION ALL
                SELECT * FROM (SELECT id, job_json FROM audits
                    WHERE public_id IS NOT NULL AND finished_at IS NOT NULL
                    ORDER BY id DESC LIMIT 50)
             ) ORDER BY id DESC",
        )
    }

    pub(crate) fn recover_audits(&self) -> Result<(), AppError> {
        let mut conn = self.connection()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        for mut job in jobs(&tx, "SELECT job_json FROM active_audits")? {
            job.state = State::Interrupted;
            save(&tx, &job)?;
        }
        tx.commit()?;
        Ok(())
    }
}
