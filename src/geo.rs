use std::{
    error::Error,
    fs,
    net::IpAddr,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};

use arc_swap::ArcSwap;
use maxminddb::{MaxMindDbError, Reader, geoip2};
use serde::Serialize;

type LoadError = Box<dyn Error + Send + Sync>;
type Database = Reader<Vec<u8>>;

pub struct Databases {
    city: Database,
    asn: Database,
    modified: [SystemTime; 2],
}

const CITY: &str = "GeoLite2-City";
const ASN: &str = "GeoLite2-ASN";

fn modified(dir: &Path) -> std::io::Result<[SystemTime; 2]> {
    let time = |name| fs::metadata(dir.join(format!("{name}.mmdb")))?.modified();
    Ok([time(CITY)?, time(ASN)?])
}

fn open(dir: &Path, name: &str) -> Result<Database, LoadError> {
    let path = dir.join(format!("{name}.mmdb"));
    let db = Reader::open_readfile(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    if db.metadata().database_type != name {
        return Err(format!("{} is not a {name} database", path.display()).into());
    }
    Ok(db)
}

impl Databases {
    pub fn load(dir: &Path) -> Result<Self, LoadError> {
        let modified =
            modified(dir).map_err(|e| format!("GeoIP directory {}: {e}", dir.display()))?;
        Ok(Self {
            modified,
            city: open(dir, CITY)?,
            asn: open(dir, ASN)?,
        })
    }

    fn refresh(dir: &Path, active: &ArcSwap<Self>) -> Result<(), LoadError> {
        if modified(dir)? != active.load().modified {
            let next = Self::load(dir)?;
            next.city.verify()?;
            next.asn.verify()?;
            active.store(Arc::new(next));
            eprintln!("Reloaded GeoLite2 databases");
        }
        Ok(())
    }

    // Loading and verifying files never blocks a request worker. Existing requests
    // keep their snapshot even after the updater replaces the files on disk.
    pub fn watch(dir: PathBuf, active: Arc<ArcSwap<Self>>) {
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_secs(30));
                if let Err(error) = Self::refresh(&dir, &active) {
                    eprintln!("Keeping current GeoLite2 databases: {error}");
                }
            }
        });
    }

    pub fn lookup(&self, ip: IpAddr, city: bool, network: bool) -> Result<Geo<'_>, MaxMindDbError> {
        let place = if city {
            self.city
                .lookup(ip)?
                .decode::<geoip2::City>()?
                .unwrap_or_default()
        } else {
            geoip2::City::default()
        };
        let asn = if network {
            self.asn.lookup(ip)?.decode::<geoip2::Asn>()?
        } else {
            None
        };
        let region = place.subdivisions.first();
        Ok(Geo {
            ip,
            city: place.city.names.english,
            region: region.and_then(|r| r.names.english),
            region_code: region.and_then(|r| r.iso_code),
            country: place.country.names.english,
            country_code: place.country.iso_code,
            continent: place.continent.names.english,
            continent_code: place.continent.code,
            postal_code: place.postal.code,
            latitude: place.location.latitude,
            longitude: place.location.longitude,
            accuracy_radius: place.location.accuracy_radius,
            timezone: place.location.time_zone,
            // MaxMind omits the flag for non-members. Without a country we don't know.
            eu: place
                .country
                .iso_code
                .map(|_| place.country.is_in_european_union.unwrap_or(false)),
            asn: asn.as_ref().and_then(|a| a.autonomous_system_number),
            organization: asn.and_then(|a| a.autonomous_system_organization),
        })
    }
}

#[derive(Serialize)]
pub struct Geo<'a> {
    pub ip: IpAddr,
    pub city: Option<&'a str>,
    pub region: Option<&'a str>,
    pub region_code: Option<&'a str>,
    pub country: Option<&'a str>,
    pub country_code: Option<&'a str>,
    pub continent: Option<&'a str>,
    pub continent_code: Option<&'a str>,
    pub postal_code: Option<&'a str>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub accuracy_radius: Option<u16>,
    pub timezone: Option<&'a str>,
    pub eu: Option<bool>,
    pub asn: Option<u32>,
    pub organization: Option<&'a str>,
}

impl Geo<'_> {
    pub fn location(&self) -> String {
        let parts: Vec<_> = [self.city, self.region, self.country]
            .into_iter()
            .flatten()
            .collect();
        if parts.is_empty() {
            "Unknown location".into()
        } else {
            parts.join(", ")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reload_keeps_the_previous_snapshot_on_failure_and_recovers() {
        let dir = tempfile::tempdir().unwrap();
        let active = ArcSwap::from_pointee(Databases::load(Path::new("tests/data")).unwrap());
        let previous = active.load_full();
        for file in ["GeoLite2-City.mmdb", "GeoLite2-ASN.mmdb"] {
            fs::copy(Path::new("tests/data").join(file), dir.path().join(file)).unwrap();
        }
        let city = dir.path().join("GeoLite2-City.mmdb");
        fs::write(&city, b"incomplete").unwrap();
        assert!(Databases::refresh(dir.path(), &active).is_err());
        assert!(Arc::ptr_eq(&previous, &active.load()));
        fs::copy("tests/data/GeoLite2-City.mmdb", &city).unwrap();
        // macOS copies can preserve the source mtime. Model a new release explicitly.
        fs::File::open(&city)
            .unwrap()
            .set_modified(SystemTime::UNIX_EPOCH)
            .unwrap();
        Databases::refresh(dir.path(), &active).unwrap();
        assert!(!Arc::ptr_eq(&previous, &active.load()));
    }
}
