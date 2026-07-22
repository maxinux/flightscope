# Addendum: FlightScope

Technical-how, options-considered, and reference material volunteered during discovery. This does not duplicate the PRD — it's the depth that architecture/downstream work will want and the PRD itself does not need to carry.

## Recommended Tech Stack (user's initial proposal — architecture to confirm)

- **UI:** Rust + egui/eframe — native, Wayland-friendly, GPU-accelerated, cross-platform if ever desired
- **Networking:** reqwest
- **Serialization:** serde
- **Async runtime:** tokio (also used for background tasks)
- **Maps:** Leaflet-in-webview OR a pure-Rust renderer (undecided)
- **Config format:** TOML
- **Local database:** SQLite
- **Packaging:** Flatpak, AppImage, native distro packages

## High-Level Architecture (proposed)

```
                +----------------------+
                |   User Interface     |
                +----------+-----------+
                           |
              Aircraft State Manager
                           |
       +-------------------+----------------+
       |                   |                |
 FlightAware        ADS-B Exchange     OpenSky
       |                   |                |
       +-------------------+----------------+
                           |
                  Normalized Aircraft Model
                           |
                 Prediction Engine
                           |
                 Visible Aircraft Ranking
```

Provider abstraction pipeline: `AircraftProvider` → `NormalizedAircraft` → Prediction Engine → Visibility Engine → UI. Switching providers should require no UI changes.

## Provider Interface (proposed trait)

```
trait AircraftProvider {
    fetch_aircraft()
    provider_name()
    rate_limits()
    supports_live()
    supports_history()
}
```

## Candidate Providers — options considered

| Provider | Notes |
|---|---|
| ADS-B Exchange | No filtering, rich API, community favorite |
| OpenSky Network | Open, academic |
| FlightAware AeroAPI | Excellent metadata; cons: rate limits, commercial |
| FlightRadar24 | Optional, if permitted by ToS |
| dump1090 (local SDR via RTL-SDR) | No internet required — pipeline: RTL-SDR → dump1090 → localhost:8080 → FlightScope. Flagged as "huge feature" for spotters who own SDR hardware. |

## Normalized Aircraft Data Model (proposed fields)

ICAO Hex, Registration, Callsign, Airline, Origin, Destination, Latitude, Longitude, Altitude, Ground speed, Vertical speed, Heading, Aircraft type, Manufacturer, Model, Operator, Wake category, Timestamp, Data age, Source, Confidence score.

## GPS / Location — priority order (proposed)

1. User-entered coordinates
2. Geoclue
3. GPSD
4. Manual pin on map

## Configuration Schema (proposed, TOML)

```toml
[location]
latitude=
longitude=
altitude=

[data]
provider="adsbexchange"
prediction=true
cache=true
refresh=5

[display]
theme="dark"
units="imperial"
show_map=true
show_compass=true
show_trails=true
```

## Prediction Engine — mechanism (technical how)

Delayed ADS-B is common; every aircraft carries current position, velocity, heading, and timestamp. When delayed:

```
Delay = now - timestamp
Future Position = speed × delay, projected along heading
```

Escalating fidelity: great-circle calculation → Kalman filter. Proposed prediction modes: **Off** (raw API location) / **Estimated** (linear prediction) / **Advanced** (turn-aware prediction) / **Future** (wind correction). Confidence displayed as High/Medium/Low; a delay ≥60s should reduce displayed confidence.

## Altitude-to-Elevation computation (technical how)

Elevation angle derived from aircraft altitude, distance, and observer altitude — needed so the direction-assistance ("look Northwest, 38°, elevation 29°") view can tell users where to physically look.

## Visible Aircraft Score — inputs (proposed ranking algorithm)

Score (not raw distance) drives sort order, weighted by: distance, altitude, bearing, heading-toward-user, brightness estimate, data freshness. Example given: a plane at 20,000 ft / 12 mi scores higher than one at 900 ft hidden behind terrain.

`[NOTE FOR ARCHITECTURE: no concrete weight values are specified here or in the PRD — this is intentionally left for architecture/implementation to originate a first-pass weighting (e.g. via a simple weighted sum, tuned empirically), not an oversight. See PRD §4.1 FR-2.]`

## Screen Concepts (visual references from discovery — not final UX)

- **Main list** — sorted by visibility score, not distance; each row shows callsign, type, route, altitude, distance, bearing arrow.
- **Compass view** — aircraft plotted around a compass rose, tap for detail.
- **AR-style directional view** — no camera; phone-like "look here" sky view with elevation angle, resembles augmented reality without needing a camera feed. Called out as ideal for outdoor/laptop use.
- **Map view** — OpenStreetMap, aircraft icons, trails, user location, predicted path.
- **Detail pane** — registration, owner, manufacturer, type, operator, origin, destination, distance, bearing, altitude, speed, heading, vertical speed, ETA overhead, data age, optional photos.

## Future Features (parking lot, post-stretch)

Sky map projection; satellite tracking (ISS, Starlink trains); weather radar overlay; live ATC audio; airport arrivals board; ML-based visibility prediction; GPX export; Home Assistant integration; OLED display mode; multi-monitor dashboard.
