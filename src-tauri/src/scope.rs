//! Account view scope (sidebar selection).
//!
//! Read queries that should respect the global account selector add
//! `AND acct_ok(t.account_id)` to their predicate. `acct_ok` is a SQL function
//! registered on the connection; it reads a thread-local selection that a
//! command sets for the duration of one call via [`enter`]. With no selection
//! (the default, and "Gesamtübersicht") every account passes — so core
//! functions, tests and background jobs behave exactly as before.
//!
//! The scope is thread-local and always set while the database mutex is held
//! by the same command, so concurrent commands cannot see each other's scope.

use rusqlite::functions::FunctionFlags;
use rusqlite::Connection;
use std::cell::RefCell;

thread_local! {
    static SCOPE: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Register `acct_ok(account_id)` on a connection (idempotent).
pub(crate) fn register(conn: &Connection) -> rusqlite::Result<()> {
    conn.create_scalar_function("acct_ok", 1, FunctionFlags::SQLITE_UTF8, |ctx| {
        let id: Option<String> = ctx.get(0)?;
        Ok(SCOPE.with(|s| match s.borrow().as_deref() {
            None => true,
            Some(sel) => id.as_deref() == Some(sel),
        }))
    })?;
    register_unassigned(conn)
}

/// Like `acct_ok`, but rows with no account at all (NULL) always pass. For
/// things that are not bound to one account (recurring series, PayPal rows that
/// are not yet matched to a bank transaction).
fn register_unassigned(conn: &Connection) -> rusqlite::Result<()> {
    conn.create_scalar_function("acct_ok_u", 1, FunctionFlags::SQLITE_UTF8, |ctx| {
        let id: Option<String> = ctx.get(0)?;
        Ok(SCOPE.with(|s| match (s.borrow().as_deref(), id.as_deref()) {
            (None, _) | (_, None) => true,
            (Some(sel), Some(id)) => id == sel,
        }))
    })
}

/// Restores the previous scope when dropped.
pub(crate) struct ScopeGuard {
    prev: Option<String>,
}

impl Drop for ScopeGuard {
    fn drop(&mut self) {
        let prev = self.prev.take();
        SCOPE.with(|s| *s.borrow_mut() = prev);
    }
}

/// Limit queries on this thread to one account until the guard is dropped.
/// `None` or an empty string means "all accounts".
pub(crate) fn enter(account_id: Option<&str>) -> ScopeGuard {
    let next = account_id.filter(|s| !s.is_empty()).map(str::to_string);
    let prev = SCOPE.with(|s| std::mem::replace(&mut *s.borrow_mut(), next));
    ScopeGuard { prev }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        register(&c).unwrap();
        c.execute_batch("CREATE TABLE t(id INTEGER, account_id TEXT); INSERT INTO t VALUES (1,'a'),(2,'b'),(3,'a');")
            .unwrap();
        c
    }

    fn count(c: &Connection) -> i64 {
        c.query_row("SELECT COUNT(*) FROM t WHERE acct_ok(account_id)", [], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn no_scope_passes_everything() {
        assert_eq!(count(&conn()), 3);
    }

    #[test]
    fn scope_filters_and_restores() {
        let c = conn();
        {
            let _g = enter(Some("a"));
            assert_eq!(count(&c), 2);
            {
                let _g2 = enter(Some("b"));
                assert_eq!(count(&c), 1);
            }
            assert_eq!(count(&c), 2);
        }
        assert_eq!(count(&c), 3);
    }

    #[test]
    fn empty_string_means_all() {
        let c = conn();
        let _g = enter(Some(""));
        assert_eq!(count(&c), 3);
    }
}
