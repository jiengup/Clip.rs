use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr::{self, NonNull};

const OK: c_int = 0;
const ROW: c_int = 100;
const DONE: c_int = 101;
const OPEN_READONLY: c_int = 1;
const OPEN_READWRITE: c_int = 2;
const OPEN_CREATE: c_int = 4;
const FCNTL_PERSIST_WAL: c_int = 10;

#[link(name = "sqlite3")]
unsafe extern "C" {
    fn sqlite3_open_v2(
        path: *const c_char,
        db: *mut *mut c_void,
        flags: c_int,
        vfs: *const c_char,
    ) -> c_int;
    fn sqlite3_close(db: *mut c_void) -> c_int;
    fn sqlite3_errmsg(db: *mut c_void) -> *const c_char;
    fn sqlite3_busy_timeout(db: *mut c_void, milliseconds: c_int) -> c_int;
    fn sqlite3_exec(
        db: *mut c_void,
        sql: *const c_char,
        callback: Option<
            unsafe extern "C" fn(*mut c_void, c_int, *mut *mut c_char, *mut *mut c_char) -> c_int,
        >,
        context: *mut c_void,
        error: *mut *mut c_char,
    ) -> c_int;
    fn sqlite3_file_control(
        db: *mut c_void,
        name: *const c_char,
        operation: c_int,
        argument: *mut c_void,
    ) -> c_int;
    fn sqlite3_prepare_v2(
        db: *mut c_void,
        sql: *const c_char,
        len: c_int,
        stmt: *mut *mut c_void,
        tail: *mut *const c_char,
    ) -> c_int;
    fn sqlite3_finalize(stmt: *mut c_void) -> c_int;
    fn sqlite3_bind_int64(stmt: *mut c_void, index: c_int, value: i64) -> c_int;
    fn sqlite3_bind_null(stmt: *mut c_void, index: c_int) -> c_int;
    fn sqlite3_bind_zeroblob64(stmt: *mut c_void, index: c_int, len: u64) -> c_int;
    fn sqlite3_bind_text(
        stmt: *mut c_void,
        index: c_int,
        value: *const c_char,
        len: c_int,
        destructor: Option<unsafe extern "C" fn(*mut c_void)>,
    ) -> c_int;
    fn sqlite3_bind_blob(
        stmt: *mut c_void,
        index: c_int,
        value: *const c_void,
        len: c_int,
        destructor: Option<unsafe extern "C" fn(*mut c_void)>,
    ) -> c_int;
    fn sqlite3_step(stmt: *mut c_void) -> c_int;
    fn sqlite3_column_int64(stmt: *mut c_void, index: c_int) -> i64;
    fn sqlite3_column_text(stmt: *mut c_void, index: c_int) -> *const u8;
    fn sqlite3_column_blob(stmt: *mut c_void, index: c_int) -> *const c_void;
    fn sqlite3_column_bytes(stmt: *mut c_void, index: c_int) -> c_int;
    fn sqlite3_last_insert_rowid(db: *mut c_void) -> i64;
    fn sqlite3_blob_open(
        db: *mut c_void,
        database: *const c_char,
        table: *const c_char,
        column: *const c_char,
        row: i64,
        writable: c_int,
        blob: *mut *mut c_void,
    ) -> c_int;
    fn sqlite3_blob_close(blob: *mut c_void) -> c_int;
    fn sqlite3_blob_bytes(blob: *mut c_void) -> c_int;
    fn sqlite3_blob_read(
        blob: *mut c_void,
        buffer: *mut c_void,
        len: c_int,
        offset: c_int,
    ) -> c_int;
    fn sqlite3_blob_write(
        blob: *mut c_void,
        buffer: *const c_void,
        len: c_int,
        offset: c_int,
    ) -> c_int;
}

#[derive(Debug)]
pub struct Error {
    pub code: c_int,
    pub message: String,
}

pub type Result<T> = std::result::Result<T, Error>;

pub enum Value<'a> {
    Integer(i64),
    Text(&'a str),
    Blob(&'a [u8]),
    ZeroBlob(u64),
    Null,
}

pub struct Database(NonNull<c_void>);

impl Database {
    pub fn open(path: &CStr, read_only: bool) -> Result<Self> {
        let flags = if read_only {
            OPEN_READONLY
        } else {
            OPEN_READWRITE | OPEN_CREATE
        };
        let mut ptr = ptr::null_mut();
        let code = unsafe { sqlite3_open_v2(path.as_ptr(), &mut ptr, flags, ptr::null()) };
        let Some(ptr) = NonNull::new(ptr) else {
            return Err(Error {
                code,
                message: "could not open SQLite database".into(),
            });
        };
        let db = Self(ptr);
        db.check(code)?;
        db.check(unsafe { sqlite3_busy_timeout(db.raw(), 750) })?;
        if !read_only {
            db.exec("PRAGMA foreign_keys = ON;")?;
        }
        Ok(db)
    }

    pub fn keep_wal_for_readers(&self) -> Result<()> {
        let mut persist: c_int = 1;
        // The read-only keyboard may open the database after its last writer closes.
        self.check(unsafe {
            sqlite3_file_control(
                self.raw(),
                c"main".as_ptr(),
                FCNTL_PERSIST_WAL,
                (&mut persist as *mut c_int).cast(),
            )
        })
    }

    pub fn exec(&self, sql: &str) -> Result<()> {
        let sql = CString::new(sql).expect("SQL source is NUL-free");
        self.check(unsafe {
            sqlite3_exec(
                self.raw(),
                sql.as_ptr(),
                None,
                ptr::null_mut(),
                ptr::null_mut(),
            )
        })
    }

    pub fn prepare<'a>(&'a self, sql: &str, values: &[Value<'_>]) -> Result<Statement<'a>> {
        let sql = CString::new(sql).expect("SQL source is NUL-free");
        let mut stmt = ptr::null_mut();
        self.check(unsafe {
            sqlite3_prepare_v2(self.raw(), sql.as_ptr(), -1, &mut stmt, ptr::null_mut())
        })?;
        let statement = Statement {
            db: self,
            stmt: NonNull::new(stmt).expect("nonempty SQL produces a statement"),
        };
        for (index, value) in values.iter().enumerate() {
            statement.bind(index as c_int + 1, value)?;
        }
        Ok(statement)
    }

    pub fn run(&self, sql: &str, values: &[Value<'_>]) -> Result<()> {
        self.prepare(sql, values)?.step()?;
        Ok(())
    }

    pub fn last_id(&self) -> i64 {
        unsafe { sqlite3_last_insert_rowid(self.raw()) }
    }

    pub fn image_blob(&self, column: &CStr, row: i64, writable: bool) -> Result<Blob<'_>> {
        let mut blob = ptr::null_mut();
        self.check(unsafe {
            sqlite3_blob_open(
                self.raw(),
                c"main".as_ptr(),
                c"clip_image".as_ptr(),
                column.as_ptr(),
                row,
                writable.into(),
                &mut blob,
            )
        })?;
        Ok(Blob {
            db: self,
            blob: NonNull::new(blob).expect("SQLite opened a BLOB"),
        })
    }

    fn raw(&self) -> *mut c_void {
        self.0.as_ptr()
    }

    fn check(&self, code: c_int) -> Result<()> {
        if code == OK {
            return Ok(());
        }
        let message = unsafe { CStr::from_ptr(sqlite3_errmsg(self.raw())) };
        Err(Error {
            code,
            message: message.to_string_lossy().into_owned(),
        })
    }
}

impl Drop for Database {
    fn drop(&mut self) {
        unsafe { sqlite3_close(self.raw()) };
    }
}

pub struct Statement<'a> {
    db: &'a Database,
    stmt: NonNull<c_void>,
}

impl Statement<'_> {
    fn bind(&self, index: c_int, value: &Value<'_>) -> Result<()> {
        let stmt = self.stmt.as_ptr();
        // SQLite's SQLITE_TRANSIENT sentinel makes SQLite copy the supplied bytes.
        let transient =
            unsafe { std::mem::transmute::<isize, Option<unsafe extern "C" fn(*mut c_void)>>(-1) };
        let result = unsafe {
            match value {
                Value::Integer(value) => sqlite3_bind_int64(stmt, index, *value),
                Value::Text(text) => sqlite3_bind_text(
                    stmt,
                    index,
                    text.as_ptr().cast(),
                    text.len() as c_int,
                    transient,
                ),
                Value::Blob(blob) => sqlite3_bind_blob(
                    stmt,
                    index,
                    blob.as_ptr().cast(),
                    blob.len() as c_int,
                    transient,
                ),
                Value::ZeroBlob(len) => sqlite3_bind_zeroblob64(stmt, index, *len),
                Value::Null => sqlite3_bind_null(stmt, index),
            }
        };
        self.db.check(result)
    }

    pub fn step(&mut self) -> Result<bool> {
        let code = unsafe { sqlite3_step(self.stmt.as_ptr()) };
        match code {
            ROW => Ok(true),
            DONE => Ok(false),
            _ => self.db.check(code).map(|()| false),
        }
    }

    pub fn integer(&self, index: c_int) -> i64 {
        unsafe { sqlite3_column_int64(self.stmt.as_ptr(), index) }
    }

    pub fn text(&self, index: c_int) -> Option<String> {
        let ptr = unsafe { sqlite3_column_text(self.stmt.as_ptr(), index) };
        if ptr.is_null() {
            return None;
        }
        let len = unsafe { sqlite3_column_bytes(self.stmt.as_ptr(), index) };
        let bytes = unsafe { std::slice::from_raw_parts(ptr, len as usize) };
        Some(String::from_utf8_lossy(bytes).into_owned())
    }

    pub fn bytes(&self, index: c_int) -> Vec<u8> {
        let ptr = unsafe { sqlite3_column_blob(self.stmt.as_ptr(), index) };
        if ptr.is_null() {
            return Vec::new();
        }
        let len = unsafe { sqlite3_column_bytes(self.stmt.as_ptr(), index) };
        unsafe { std::slice::from_raw_parts(ptr.cast(), len as usize) }.to_vec()
    }
}

impl Drop for Statement<'_> {
    fn drop(&mut self) {
        unsafe { sqlite3_finalize(self.stmt.as_ptr()) };
    }
}

pub struct Blob<'a> {
    db: &'a Database,
    blob: NonNull<c_void>,
}

impl Blob<'_> {
    pub fn len(&self) -> usize {
        unsafe { sqlite3_blob_bytes(self.blob.as_ptr()) as usize }
    }

    pub fn read(&self, offset: usize, buffer: &mut [u8]) -> Result<()> {
        self.db.check(unsafe {
            sqlite3_blob_read(
                self.blob.as_ptr(),
                buffer.as_mut_ptr().cast(),
                buffer.len() as c_int,
                offset as c_int,
            )
        })
    }

    pub fn write(&mut self, offset: usize, buffer: &[u8]) -> Result<()> {
        self.db.check(unsafe {
            sqlite3_blob_write(
                self.blob.as_ptr(),
                buffer.as_ptr().cast(),
                buffer.len() as c_int,
                offset as c_int,
            )
        })
    }
}

impl Drop for Blob<'_> {
    fn drop(&mut self) {
        unsafe { sqlite3_blob_close(self.blob.as_ptr()) };
    }
}
