//! `Cache` port implementation backed by SQLite (architecture AD-6:
//! latest-snapshot-shaped, own `CacheError`).
//!
//! Unlike this project's network (`adsb_exchange.rs`) and D-Bus
//! (`geoclue.rs`) adapters -- which have an established "can't meaningfully
//! unit test real I/O" carve-out, verified manually instead -- SQLite has a
//! first-class in-memory testing mode (`rusqlite::Connection::open_in_memory`),
//! so this file is held to the same thorough-unit-testing bar as `domain/`
//! and `config.rs`, not that carve-out.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension, params};

use crate::domain::NormalizedAircraft;
use crate::ports::{
    AircraftMetadata, AircraftMetadataCache, AircraftMetadataCacheError, Cache, CacheError, Route,
    RouteCache, RouteCacheError,
};

/// Resolves the cache database file path via XDG conventions:
/// `$XDG_CACHE_HOME/flightscope/cache.db`, falling back to
/// `$HOME/.cache/flightscope/cache.db`. Mirrors `config::default_config_path`'s
/// exact pattern, but under the cache (not config) XDG base dir -- this data
/// is provider-refetchable and safe to delete, unlike the TOML config.
pub fn default_cache_db_path() -> PathBuf {
    let base = std::env::var("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            let home = std::env::var("HOME").unwrap_or_default();
            PathBuf::from(home).join(".cache")
        });
    base.join("flightscope").join("cache.db")
}

const CREATE_TABLE_SQL: &str = "
    CREATE TABLE IF NOT EXISTS aircraft_cache (
        icao_hex TEXT PRIMARY KEY,
        callsign TEXT,
        registration TEXT,
        aircraft_type TEXT,
        manufacturer TEXT,
        operator TEXT,
        origin TEXT,
        destination TEXT,
        airline TEXT,
        latitude REAL NOT NULL,
        longitude REAL NOT NULL,
        altitude_ft REAL,
        ground_speed_kt REAL,
        vertical_speed_fpm REAL,
        heading_deg REAL,
        squawk TEXT,
        category TEXT,
        data_timestamp TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS route_cache (
        callsign TEXT PRIMARY KEY,
        origin_icao TEXT NOT NULL,
        origin_iata TEXT,
        origin_name TEXT NOT NULL,
        destination_icao TEXT NOT NULL,
        destination_iata TEXT,
        destination_name TEXT NOT NULL,
        airline_name TEXT,
        airline_iata TEXT,
        airline_icao TEXT,
        cached_at TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS aircraft_metadata_cache (
        icao_hex TEXT PRIMARY KEY,
        registration TEXT NOT NULL,
        type_description TEXT,
        icao_type TEXT,
        manufacturer TEXT,
        registered_owner TEXT,
        photo_url TEXT,
        cached_at TEXT NOT NULL
    )";

/// `Cache` implementation backed by a SQLite database file (AD-6).
pub struct SqliteCache {
    conn: Connection,
}

impl SqliteCache {
    /// Opens (creating if missing) the SQLite database at `path`, creating
    /// its parent directory first if needed -- `rusqlite::Connection::open`
    /// fails if the parent doesn't exist, unlike `Config::load`, which only
    /// ever reads an existing file. Runs the fixed schema's `CREATE TABLE IF
    /// NOT EXISTS` -- safe to call on every startup (AD-6: "v1 ships a
    /// single fixed SQLite schema; no migration strategy").
    pub fn open(path: &Path) -> Result<Self, CacheError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| CacheError::Unavailable(e.to_string()))?;
        }
        let conn = Connection::open(path).map_err(|e| CacheError::Unavailable(e.to_string()))?;
        Self::from_connection(conn)
    }

    fn from_connection(conn: Connection) -> Result<Self, CacheError> {
        conn.execute_batch(CREATE_TABLE_SQL)
            .map_err(|e| CacheError::QueryFailed(e.to_string()))?;
        Self::migrate_route_cache_airline_columns(&conn)?;
        Ok(Self { conn })
    }

    /// Review patch (Story 8.1): `route_cache` has shipped without
    /// `airline_iata`/`airline_icao` since Story 6.1 -- `CREATE TABLE IF NOT
    /// EXISTS` above is a no-op for any database that already has the
    /// table, so an existing installation's `cache.db` would otherwise
    /// never gain these two columns, and the next `upsert_route`/`get_route`
    /// call would fail at the SQL layer with "no such column". SQLite has no
    /// `ADD COLUMN IF NOT EXISTS`, so each `ALTER TABLE` is attempted and a
    /// "duplicate column name" failure (the column already exists -- true
    /// for any fresh database, since `CREATE_TABLE_SQL` above already
    /// declares both) is treated as success, not an error; any other
    /// failure still propagates.
    fn migrate_route_cache_airline_columns(conn: &Connection) -> Result<(), CacheError> {
        for column in ["airline_iata", "airline_icao"] {
            let result = conn.execute(
                &format!("ALTER TABLE route_cache ADD COLUMN {column} TEXT"),
                [],
            );
            if let Err(err) = result {
                let message = err.to_string();
                if !message.contains("duplicate column name") {
                    return Err(CacheError::QueryFailed(message));
                }
            }
        }
        Ok(())
    }

    #[cfg(test)]
    fn open_in_memory() -> Self {
        Self::from_connection(
            Connection::open_in_memory().expect("in-memory connection should open"),
        )
        .expect("schema creation should succeed")
    }
}

/// Maps one `SELECT`ed row to a `NormalizedAircraft` -- shared by
/// `get_aircraft` and `get_all_aircraft` so their column-order/field-mapping
/// can't drift out of sync with each other.
fn row_to_aircraft(row: &rusqlite::Row<'_>) -> rusqlite::Result<NormalizedAircraft> {
    Ok(NormalizedAircraft {
        icao_hex: row.get(0)?,
        callsign: row.get(1)?,
        registration: row.get(2)?,
        aircraft_type: row.get(3)?,
        manufacturer: row.get(4)?,
        operator: row.get(5)?,
        origin: row.get(6)?,
        destination: row.get(7)?,
        airline: row.get(8)?,
        latitude: row.get(9)?,
        longitude: row.get(10)?,
        altitude_ft: row.get(11)?,
        ground_speed_kt: row.get(12)?,
        vertical_speed_fpm: row.get(13)?,
        heading_deg: row.get(14)?,
        squawk: row.get(15)?,
        category: row.get(16)?,
        data_timestamp: row.get(17)?,
    })
}

impl Cache for SqliteCache {
    fn upsert_aircraft(&self, aircraft: &NormalizedAircraft) -> Result<(), CacheError> {
        self.conn
            .execute(
                "INSERT OR REPLACE INTO aircraft_cache (
                    icao_hex, callsign, registration, aircraft_type, manufacturer,
                    operator, origin, destination, airline, latitude, longitude,
                    altitude_ft, ground_speed_kt, vertical_speed_fpm, heading_deg,
                    squawk, category, data_timestamp
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
                params![
                    aircraft.icao_hex,
                    aircraft.callsign,
                    aircraft.registration,
                    aircraft.aircraft_type,
                    aircraft.manufacturer,
                    aircraft.operator,
                    aircraft.origin,
                    aircraft.destination,
                    aircraft.airline,
                    aircraft.latitude,
                    aircraft.longitude,
                    aircraft.altitude_ft,
                    aircraft.ground_speed_kt,
                    aircraft.vertical_speed_fpm,
                    aircraft.heading_deg,
                    aircraft.squawk,
                    aircraft.category,
                    aircraft.data_timestamp,
                ],
            )
            .map_err(|e| CacheError::QueryFailed(e.to_string()))?;
        Ok(())
    }

    fn get_aircraft(&self, icao_hex: &str) -> Result<Option<NormalizedAircraft>, CacheError> {
        self.conn
            .query_row(
                "SELECT icao_hex, callsign, registration, aircraft_type, manufacturer,
                        operator, origin, destination, airline, latitude, longitude,
                        altitude_ft, ground_speed_kt, vertical_speed_fpm, heading_deg,
                        squawk, category, data_timestamp
                 FROM aircraft_cache WHERE icao_hex = ?1",
                params![icao_hex],
                row_to_aircraft,
            )
            .optional()
            .map_err(|e| CacheError::QueryFailed(e.to_string()))
    }

    fn get_all_aircraft(&self) -> Result<Vec<NormalizedAircraft>, CacheError> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT icao_hex, callsign, registration, aircraft_type, manufacturer,
                        operator, origin, destination, airline, latitude, longitude,
                        altitude_ft, ground_speed_kt, vertical_speed_fpm, heading_deg,
                        squawk, category, data_timestamp
                 FROM aircraft_cache",
            )
            .map_err(|e| CacheError::QueryFailed(e.to_string()))?;
        stmt.query_map([], row_to_aircraft)
            .map_err(|e| CacheError::QueryFailed(e.to_string()))?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|e| CacheError::QueryFailed(e.to_string()))
    }
}

/// Maps one `SELECT`ed row to a `(Route, DateTime<Utc>)` pair -- shared by
/// nothing else yet (only `get_route` reads this table), but kept as its own
/// function anyway to match `row_to_aircraft`'s convention: write-side field
/// order (`upsert_route`) and read-side field order (`get_route`) can't
/// silently drift apart from each other.
fn row_to_route(row: &rusqlite::Row<'_>) -> rusqlite::Result<(Route, DateTime<Utc>)> {
    let route = Route {
        origin_icao: row.get(0)?,
        origin_iata: row.get(1)?,
        origin_name: row.get(2)?,
        destination_icao: row.get(3)?,
        destination_iata: row.get(4)?,
        destination_name: row.get(5)?,
        airline_name: row.get(6)?,
        airline_iata: row.get(7)?,
        airline_icao: row.get(8)?,
    };
    let cached_at: DateTime<Utc> = row.get(9)?;
    Ok((route, cached_at))
}

impl RouteCache for SqliteCache {
    fn upsert_route(&self, callsign: &str, route: &Route) -> Result<(), RouteCacheError> {
        // Trimmed to match `RouteLookup::lookup_route`'s own normalization
        // -- without this, a caller keying the cache with a differently-
        // padded callsign than the one used for the HTTP lookup would
        // silently never hit the cache for that aircraft.
        let callsign = callsign.trim();
        self.conn
            .execute(
                "INSERT OR REPLACE INTO route_cache (
                    callsign, origin_icao, origin_iata, origin_name,
                    destination_icao, destination_iata, destination_name,
                    airline_name, airline_iata, airline_icao, cached_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    callsign,
                    route.origin_icao,
                    route.origin_iata,
                    route.origin_name,
                    route.destination_icao,
                    route.destination_iata,
                    route.destination_name,
                    route.airline_name,
                    route.airline_iata,
                    route.airline_icao,
                    Utc::now(),
                ],
            )
            .map_err(|e| RouteCacheError::QueryFailed(e.to_string()))?;
        Ok(())
    }

    fn get_route(&self, callsign: &str) -> Result<Option<(Route, DateTime<Utc>)>, RouteCacheError> {
        let callsign = callsign.trim();
        self.conn
            .query_row(
                "SELECT origin_icao, origin_iata, origin_name,
                        destination_icao, destination_iata, destination_name,
                        airline_name, airline_iata, airline_icao, cached_at
                 FROM route_cache WHERE callsign = ?1",
                params![callsign],
                row_to_route,
            )
            .optional()
            .map_err(|e| RouteCacheError::QueryFailed(e.to_string()))
    }
}

/// Maps one `SELECT`ed row to a `(AircraftMetadata, DateTime<Utc>)` pair --
/// mirrors `row_to_route`'s exact convention, so write-side field order
/// (`upsert_metadata`) and read-side field order (`get_metadata`) can't
/// silently drift apart from each other.
fn row_to_metadata(row: &rusqlite::Row<'_>) -> rusqlite::Result<(AircraftMetadata, DateTime<Utc>)> {
    let metadata = AircraftMetadata {
        registration: row.get(0)?,
        type_description: row.get(1)?,
        icao_type: row.get(2)?,
        manufacturer: row.get(3)?,
        registered_owner: row.get(4)?,
        photo_url: row.get(5)?,
    };
    let cached_at: DateTime<Utc> = row.get(6)?;
    Ok((metadata, cached_at))
}

impl AircraftMetadataCache for SqliteCache {
    fn upsert_metadata(
        &self,
        icao_hex: &str,
        metadata: &AircraftMetadata,
    ) -> Result<(), AircraftMetadataCacheError> {
        // Trimmed and lowercased to match `NormalizedAircraft.icao_hex`'s
        // established lowercase convention -- without this, a caller keying
        // the cache with a differently-cased hex than the one used for the
        // HTTP lookup would silently never hit the cache for that aircraft.
        let icao_hex = icao_hex.trim().to_lowercase();
        self.conn
            .execute(
                "INSERT OR REPLACE INTO aircraft_metadata_cache (
                    icao_hex, registration, type_description, icao_type,
                    manufacturer, registered_owner, photo_url, cached_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    icao_hex,
                    metadata.registration,
                    metadata.type_description,
                    metadata.icao_type,
                    metadata.manufacturer,
                    metadata.registered_owner,
                    metadata.photo_url,
                    Utc::now(),
                ],
            )
            .map_err(|e| AircraftMetadataCacheError::QueryFailed(e.to_string()))?;
        Ok(())
    }

    fn get_metadata(
        &self,
        icao_hex: &str,
    ) -> Result<Option<(AircraftMetadata, DateTime<Utc>)>, AircraftMetadataCacheError> {
        let icao_hex = icao_hex.trim().to_lowercase();
        self.conn
            .query_row(
                "SELECT registration, type_description, icao_type,
                        manufacturer, registered_owner, photo_url, cached_at
                 FROM aircraft_metadata_cache WHERE icao_hex = ?1",
                params![icao_hex],
                row_to_metadata,
            )
            .optional()
            .map_err(|e| AircraftMetadataCacheError::QueryFailed(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A temp DB file (and its parent dir) that deletes itself on drop --
    /// mirrors `config.rs`'s own `TempToml` test-helper pattern exactly.
    struct TempCacheDb(PathBuf);

    impl TempCacheDb {
        fn new() -> Self {
            static COUNTER: AtomicU32 = AtomicU32::new(0);
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir()
                .join(format!("flightscope-test-cache-{}-{n}", std::process::id()));
            Self(dir.join("cache.db"))
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempCacheDb {
        fn drop(&mut self) {
            if let Some(parent) = self.0.parent() {
                let _ = std::fs::remove_dir_all(parent);
            }
        }
    }

    fn sample_aircraft(icao_hex: &str) -> NormalizedAircraft {
        NormalizedAircraft {
            icao_hex: icao_hex.to_string(),
            callsign: Some("UAL123".to_string()),
            registration: Some("N12345".to_string()),
            aircraft_type: Some("B738".to_string()),
            manufacturer: Some("Boeing".to_string()),
            operator: Some("United Airlines".to_string()),
            origin: Some("DEN".to_string()),
            destination: Some("ORD".to_string()),
            airline: Some("United".to_string()),
            latitude: 39.7392,
            longitude: -104.9903,
            altitude_ft: Some(35_000.0),
            ground_speed_kt: Some(450.0),
            vertical_speed_fpm: Some(-500.0),
            heading_deg: Some(90.0),
            squawk: Some("1200".to_string()),
            category: Some("A3".to_string()),
            data_timestamp: chrono::DateTime::parse_from_rfc3339("2026-07-23T12:00:00Z")
                .unwrap()
                .with_timezone(&chrono::Utc),
        }
    }

    #[test]
    fn get_aircraft_for_never_inserted_icao_hex_returns_none() {
        let cache = SqliteCache::open_in_memory();
        assert_eq!(cache.get_aircraft("abc123").unwrap(), None);
    }

    #[test]
    fn upsert_then_get_round_trips_every_field() {
        let cache = SqliteCache::open_in_memory();
        let aircraft = sample_aircraft("abc123");
        cache.upsert_aircraft(&aircraft).unwrap();
        let fetched = cache.get_aircraft("abc123").unwrap();
        assert_eq!(fetched, Some(aircraft));
    }

    #[test]
    fn upsert_then_get_preserves_sub_second_timestamp_precision() {
        let cache = SqliteCache::open_in_memory();
        let mut aircraft = sample_aircraft("abc123");
        aircraft.data_timestamp = chrono::DateTime::parse_from_rfc3339("2026-07-23T12:00:00.123Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        cache.upsert_aircraft(&aircraft).unwrap();
        let fetched = cache.get_aircraft("abc123").unwrap().unwrap();
        assert_eq!(fetched.data_timestamp, aircraft.data_timestamp);
    }

    #[test]
    fn get_all_aircraft_on_an_empty_cache_returns_an_empty_vec_not_an_error() {
        let cache = SqliteCache::open_in_memory();
        assert_eq!(cache.get_all_aircraft().unwrap(), vec![]);
    }

    #[test]
    fn get_all_aircraft_returns_every_distinct_upserted_aircraft() {
        let cache = SqliteCache::open_in_memory();
        let first = sample_aircraft("abc123");
        let second = sample_aircraft("def456");
        cache.upsert_aircraft(&first).unwrap();
        cache.upsert_aircraft(&second).unwrap();

        let mut all = cache.get_all_aircraft().unwrap();
        all.sort_by(|a, b| a.icao_hex.cmp(&b.icao_hex));
        assert_eq!(all, vec![first, second]);
    }

    #[test]
    fn get_all_aircraft_reflects_upsert_semantics_not_duplicates() {
        let cache = SqliteCache::open_in_memory();
        let mut aircraft = sample_aircraft("abc123");
        cache.upsert_aircraft(&aircraft).unwrap();
        aircraft.callsign = Some("UAL999".to_string());
        cache.upsert_aircraft(&aircraft).unwrap();

        let all = cache.get_all_aircraft().unwrap();
        assert_eq!(all.len(), 1, "an update should not produce a second row");
        assert_eq!(all[0].callsign, Some("UAL999".to_string()));
    }

    #[test]
    fn second_upsert_for_the_same_icao_hex_updates_rather_than_duplicates() {
        let cache = SqliteCache::open_in_memory();
        let mut aircraft = sample_aircraft("abc123");
        cache.upsert_aircraft(&aircraft).unwrap();

        aircraft.callsign = Some("UAL999".to_string());
        aircraft.altitude_ft = Some(10_000.0);
        cache.upsert_aircraft(&aircraft).unwrap();

        let count: i64 = cache
            .conn
            .query_row("SELECT COUNT(*) FROM aircraft_cache", [], |row| row.get(0))
            .unwrap();
        assert_eq!(
            count, 1,
            "should update the existing row, not insert a second one"
        );

        let fetched = cache.get_aircraft("abc123").unwrap().unwrap();
        assert_eq!(fetched.callsign, Some("UAL999".to_string()));
        assert_eq!(fetched.altitude_ft, Some(10_000.0));
    }

    #[test]
    fn opening_the_same_path_twice_does_not_error() {
        let temp = TempCacheDb::new();
        let _first = SqliteCache::open(temp.path()).expect("first open should succeed");
        let _second = SqliteCache::open(temp.path())
            .expect("second open (schema already exists) should succeed");
    }

    #[test]
    fn default_cache_db_path_ends_in_flightscope_cache_db() {
        let path = default_cache_db_path();
        assert!(path.ends_with("flightscope/cache.db"));
    }

    fn sample_route() -> Route {
        Route {
            origin_icao: "PANC".to_string(),
            origin_iata: Some("ANC".to_string()),
            origin_name: "Ted Stevens Anchorage International Airport".to_string(),
            destination_icao: "KORD".to_string(),
            destination_iata: Some("ORD".to_string()),
            destination_name: "Chicago O'Hare International Airport".to_string(),
            airline_name: Some("United Airlines".to_string()),
            airline_iata: Some("UA".to_string()),
            airline_icao: Some("UAL".to_string()),
        }
    }

    #[test]
    fn get_route_for_never_inserted_callsign_returns_none() {
        let cache = SqliteCache::open_in_memory();
        assert_eq!(cache.get_route("UAL123").unwrap(), None);
    }

    #[test]
    fn upsert_then_get_route_round_trips_every_field() {
        let cache = SqliteCache::open_in_memory();
        let route = sample_route();
        cache.upsert_route("UAL123", &route).unwrap();
        let (fetched, _cached_at) = cache.get_route("UAL123").unwrap().unwrap();
        assert_eq!(fetched, route);
    }

    #[test]
    fn migrate_route_cache_airline_columns_adds_missing_columns_to_a_pre_existing_table() {
        let conn = Connection::open_in_memory().unwrap();
        // Simulates a `route_cache` table created by a version of this app
        // before Story 8.1 -- no `airline_iata`/`airline_icao` columns.
        conn.execute_batch(
            "CREATE TABLE route_cache (
                callsign TEXT PRIMARY KEY,
                origin_icao TEXT NOT NULL,
                origin_iata TEXT,
                origin_name TEXT NOT NULL,
                destination_icao TEXT NOT NULL,
                destination_iata TEXT,
                destination_name TEXT NOT NULL,
                airline_name TEXT,
                cached_at TEXT NOT NULL
            );",
        )
        .unwrap();

        SqliteCache::migrate_route_cache_airline_columns(&conn).expect(
            "migration should succeed against a pre-existing table missing the new columns",
        );

        let cache = SqliteCache { conn };
        let route = sample_route();
        cache.upsert_route("UAL123", &route).unwrap();
        let (fetched, _cached_at) = cache.get_route("UAL123").unwrap().unwrap();
        assert_eq!(
            fetched, route,
            "the migrated table should accept and round-trip the new airline_iata/airline_icao columns"
        );
    }

    #[test]
    fn migrate_route_cache_airline_columns_is_a_no_op_on_an_already_migrated_table() {
        let cache = SqliteCache::open_in_memory();
        // `open_in_memory` already ran the migration once via `from_connection`
        // -- running it again must not error just because both columns
        // already exist.
        SqliteCache::migrate_route_cache_airline_columns(&cache.conn)
            .expect("re-running the migration against an already-migrated table should be a no-op");
    }

    #[test]
    fn upsert_with_a_padded_callsign_is_found_by_get_with_the_trimmed_equivalent() {
        let cache = SqliteCache::open_in_memory();
        let route = sample_route();
        cache.upsert_route("  UAL123  ", &route).unwrap();
        let (fetched, _cached_at) = cache.get_route("UAL123").unwrap().unwrap();
        assert_eq!(fetched, route);
    }

    #[test]
    fn upsert_then_get_route_preserves_the_cached_at_timestamp() {
        let cache = SqliteCache::open_in_memory();
        let before = Utc::now();
        cache.upsert_route("UAL123", &sample_route()).unwrap();
        let after = Utc::now();

        let (_route, cached_at) = cache.get_route("UAL123").unwrap().unwrap();
        assert!(
            cached_at >= before && cached_at <= after,
            "cached_at ({cached_at}) should fall between {before} and {after}"
        );
    }

    #[test]
    fn second_upsert_for_the_same_callsign_updates_rather_than_duplicates() {
        let cache = SqliteCache::open_in_memory();
        cache.upsert_route("UAL123", &sample_route()).unwrap();

        let mut updated = sample_route();
        updated.destination_icao = "KJFK".to_string();
        cache.upsert_route("UAL123", &updated).unwrap();

        let count: i64 = cache
            .conn
            .query_row("SELECT COUNT(*) FROM route_cache", [], |row| row.get(0))
            .unwrap();
        assert_eq!(
            count, 1,
            "should update the existing row, not insert a second one"
        );

        let (fetched, _) = cache.get_route("UAL123").unwrap().unwrap();
        assert_eq!(fetched.destination_icao, "KJFK");
    }

    #[test]
    fn route_cache_and_aircraft_cache_coexist_in_the_same_database() {
        let cache = SqliteCache::open_in_memory();
        cache.upsert_aircraft(&sample_aircraft("abc123")).unwrap();
        cache.upsert_route("UAL123", &sample_route()).unwrap();

        assert!(cache.get_aircraft("abc123").unwrap().is_some());
        assert!(cache.get_route("UAL123").unwrap().is_some());
    }

    fn sample_metadata() -> AircraftMetadata {
        AircraftMetadata {
            registration: "EI-EJG".to_string(),
            type_description: Some("A330 202".to_string()),
            icao_type: Some("A332".to_string()),
            manufacturer: Some("Airbus".to_string()),
            registered_owner: Some("Italia Trasporto Aereo".to_string()),
            photo_url: Some(
                "https://airport-data.com/images/aircraft/001/747/001747494.jpg".to_string(),
            ),
        }
    }

    #[test]
    fn get_metadata_for_never_inserted_icao_hex_returns_none() {
        let cache = SqliteCache::open_in_memory();
        assert_eq!(cache.get_metadata("4ca87c").unwrap(), None);
    }

    #[test]
    fn upsert_then_get_metadata_round_trips_every_field() {
        let cache = SqliteCache::open_in_memory();
        let metadata = sample_metadata();
        cache.upsert_metadata("4ca87c", &metadata).unwrap();
        let (fetched, _cached_at) = cache.get_metadata("4ca87c").unwrap().unwrap();
        assert_eq!(fetched, metadata);
    }

    #[test]
    fn upsert_with_a_padded_uppercase_icao_hex_is_found_by_get_with_the_trimmed_lowercase_equivalent()
     {
        let cache = SqliteCache::open_in_memory();
        let metadata = sample_metadata();
        cache.upsert_metadata("  4CA87C  ", &metadata).unwrap();
        let (fetched, _cached_at) = cache.get_metadata("4ca87c").unwrap().unwrap();
        assert_eq!(fetched, metadata);
    }

    #[test]
    fn upsert_then_get_metadata_preserves_the_cached_at_timestamp() {
        let cache = SqliteCache::open_in_memory();
        let before = Utc::now();
        cache.upsert_metadata("4ca87c", &sample_metadata()).unwrap();
        let after = Utc::now();

        let (_metadata, cached_at) = cache.get_metadata("4ca87c").unwrap().unwrap();
        assert!(
            cached_at >= before && cached_at <= after,
            "cached_at ({cached_at}) should fall between {before} and {after}"
        );
    }

    #[test]
    fn second_upsert_for_the_same_icao_hex_updates_the_metadata_row_rather_than_duplicating() {
        let cache = SqliteCache::open_in_memory();
        cache.upsert_metadata("4ca87c", &sample_metadata()).unwrap();

        let mut updated = sample_metadata();
        updated.registered_owner = Some("A Different Owner".to_string());
        cache.upsert_metadata("4ca87c", &updated).unwrap();

        let count: i64 = cache
            .conn
            .query_row("SELECT COUNT(*) FROM aircraft_metadata_cache", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(
            count, 1,
            "should update the existing row, not insert a second one"
        );

        let (fetched, _) = cache.get_metadata("4ca87c").unwrap().unwrap();
        assert_eq!(
            fetched.registered_owner,
            Some("A Different Owner".to_string())
        );
    }

    #[test]
    fn aircraft_metadata_cache_coexists_with_aircraft_cache_and_route_cache_in_the_same_database() {
        let cache = SqliteCache::open_in_memory();
        cache.upsert_aircraft(&sample_aircraft("abc123")).unwrap();
        cache.upsert_route("UAL123", &sample_route()).unwrap();
        cache.upsert_metadata("4ca87c", &sample_metadata()).unwrap();

        assert!(cache.get_aircraft("abc123").unwrap().is_some());
        assert!(cache.get_route("UAL123").unwrap().is_some());
        assert!(cache.get_metadata("4ca87c").unwrap().is_some());
    }
}
