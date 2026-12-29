//! Version 1 binary history: little-endian header and fixed-size CRC32 records.
//! The caller handles storage, exact record counts and trailing bytes.
use crate::{
    Co2, Error, Humidity, Instant, Measurement, Observation, Reading, Sample, SensorError,
    Temperature,
    history::{SessionId, StoredSample},
};

const MAGIC: [u8; 4] = *b"PAQH";
const VERSION: u8 = 1;
pub const HEADER_SIZE: usize = 9;
const PAYLOAD_SIZE: usize = 22;
pub const RECORD_SIZE: usize = PAYLOAD_SIZE + 4;

#[derive(Debug, Eq, PartialEq)]
pub enum FormatError {
    InvalidHeader,
    UnsupportedVersion(u8),
    InvalidRecord,
    Checksum,
}

#[must_use]
pub const fn encode_header(count: u32) -> [u8; HEADER_SIZE] {
    let [a, b, c, d] = count.to_le_bytes();
    let [m0, m1, m2, m3] = MAGIC;
    [m0, m1, m2, m3, VERSION, a, b, c, d]
}

pub fn decode_header(bytes: [u8; HEADER_SIZE]) -> Result<u32, FormatError> {
    let [a, b, c, d, version, n0, n1, n2, n3] = bytes;
    if [a, b, c, d] != MAGIC {
        return Err(FormatError::InvalidHeader);
    }
    if version != VERSION {
        return Err(FormatError::UnsupportedVersion(version));
    }
    Ok(u32::from_le_bytes([n0, n1, n2, n3]))
}

fn encode_field<T>(field: Measurement<T>, encode: impl FnOnce(T) -> [u8; 2]) -> [u8; 3] {
    match field {
        Measurement::Valid(value) => {
            let [a, b] = encode(value);
            [1, a, b]
        }
        Measurement::Missing => [0; 3],
        Measurement::Invalid => [2, 0, 0],
    }
}

fn decode_field<T>(
    bytes: [u8; 3],
    decode: impl FnOnce([u8; 2]) -> Result<T, Error>,
) -> Result<Measurement<T>, FormatError> {
    match bytes {
        [0, 0, 0] => Ok(Measurement::Missing),
        [2, 0, 0] => Ok(Measurement::Invalid),
        [1, a, b] => decode([a, b])
            .map(Measurement::Valid)
            .map_err(|_| FormatError::InvalidRecord),
        _ => Err(FormatError::InvalidRecord),
    }
}

fn encode_observation(observation: Observation) -> [u8; 10] {
    match observation {
        Observation::Reading(reading) => {
            let [c, c0, c1] = encode_field(reading.co2, |v| v.ppm().to_le_bytes());
            let [t, t0, t1] =
                encode_field(reading.temperature, |v| v.centi_celsius().to_le_bytes());
            let [h, h0, h1] = encode_field(reading.humidity, |v| v.centipercent().to_le_bytes());
            [1, c, c0, c1, t, t0, t1, h, h0, h1]
        }
        Observation::Missing => [0; 10],
        Observation::Fault(SensorError::Communication) => [2, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        Observation::Fault(SensorError::InvalidData) => [3, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    }
}

fn decode_observation(bytes: [u8; 10]) -> Result<Observation, FormatError> {
    match bytes {
        [0, 0, 0, 0, 0, 0, 0, 0, 0, 0] => Ok(Observation::Missing),
        [2, 0, 0, 0, 0, 0, 0, 0, 0, 0] => Ok(Observation::Fault(SensorError::Communication)),
        [3, 0, 0, 0, 0, 0, 0, 0, 0, 0] => Ok(Observation::Fault(SensorError::InvalidData)),
        [1, c, c0, c1, t, t0, t1, h, h0, h1] => Ok(Observation::Reading(Reading {
            co2: decode_field([c, c0, c1], |v| Co2::from_ppm(u16::from_le_bytes(v)))?,
            temperature: decode_field([t, t0, t1], |v| {
                Temperature::from_centi_celsius(i16::from_le_bytes(v))
            })?,
            humidity: decode_field([h, h0, h1], |v| {
                Humidity::from_centipercent(u16::from_le_bytes(v))
            })?,
        })),
        _ => Err(FormatError::InvalidRecord),
    }
}

// CRC-32/ISO-HDLC, reflected polynomial; detects accidental corruption.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ if crc & 1 == 1 { 0xedb8_8320 } else { 0 };
        }
    }
    !crc
}

#[must_use]
pub fn encode_record(stored: StoredSample) -> [u8; RECORD_SIZE] {
    let mut bytes = [0; RECORD_SIZE];
    let (payload, checksum) = bytes.split_at_mut(PAYLOAD_SIZE);
    let fields = stored
        .session
        .get()
        .to_le_bytes()
        .into_iter()
        .chain(stored.sample.at.0.to_le_bytes())
        .chain(encode_observation(stored.sample.observation));
    for (slot, value) in payload.iter_mut().zip(fields) {
        *slot = value;
    }
    checksum.copy_from_slice(&crc32(payload).to_le_bytes());
    bytes
}

pub fn decode_record(bytes: [u8; RECORD_SIZE]) -> Result<StoredSample, FormatError> {
    let (payload, checksum) = bytes.split_at(PAYLOAD_SIZE);
    if crc32(payload).to_le_bytes() != checksum {
        return Err(FormatError::Checksum);
    }
    let (id, rest) = payload
        .split_first_chunk::<4>()
        .ok_or(FormatError::InvalidRecord)?;
    let (time, rest) = rest
        .split_first_chunk::<8>()
        .ok_or(FormatError::InvalidRecord)?;
    let observation = rest.try_into().map_err(|_| FormatError::InvalidRecord)?;
    Ok(StoredSample {
        session: SessionId::new(u32::from_le_bytes(*id)).ok_or(FormatError::InvalidRecord)?,
        sample: Sample {
            at: Instant(u64::from_le_bytes(*time)),
            observation: decode_observation(observation)?,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_preserves_all_observation_states() {
        let reading = Reading {
            co2: Measurement::Valid(Co2::from_ppm(u16::MAX).expect("valid CO2")),
            temperature: Measurement::Valid(
                Temperature::from_centi_celsius(-27315).expect("valid temperature"),
            ),
            humidity: Measurement::Valid(
                Humidity::from_centipercent(10000).expect("valid humidity"),
            ),
        };
        for observation in [
            Observation::Reading(reading),
            Observation::Reading(Reading {
                co2: Measurement::Missing,
                temperature: Measurement::Invalid,
                humidity: Measurement::Missing,
            }),
            Observation::Reading(Reading {
                co2: Measurement::Invalid,
                temperature: Measurement::Missing,
                humidity: Measurement::Invalid,
            }),
            Observation::Missing,
            Observation::Fault(SensorError::Communication),
            Observation::Fault(SensorError::InvalidData),
        ] {
            let stored = StoredSample {
                session: SessionId::new(u32::MAX).expect("valid session"),
                sample: Sample {
                    at: Instant(u64::MAX),
                    observation,
                },
            };
            assert_eq!(decode_record(encode_record(stored)), Ok(stored));
            let bytes = encode_record(stored);
            for offset in 0..RECORD_SIZE {
                let mut damaged = bytes;
                *damaged.get_mut(offset).expect("record byte") ^= 1;
                assert_eq!(decode_record(damaged), Err(FormatError::Checksum));
            }
        }
    }

    #[test]
    fn rejects_semantically_invalid_records_even_with_valid_crc() {
        let invalid = [
            [1, 1, 0, 0, 0, 0, 0, 0, 0, 0],     // zero CO2
            [1, 0, 0, 0, 1, 0, 128, 0, 0, 0],   // below absolute zero
            [1, 0, 0, 0, 0, 0, 0, 1, 255, 255], // humidity out of range
            [9, 0, 0, 0, 0, 0, 0, 0, 0, 0],     // unknown observation
            [1, 3, 0, 0, 0, 0, 0, 0, 0, 0],     // unknown field state
        ];
        for obs in invalid {
            assert_eq!(decode_observation(obs), Err(FormatError::InvalidRecord));
        }
        let mut bytes = encode_record(StoredSample {
            session: SessionId::FIRST,
            sample: Sample {
                at: Instant(0),
                observation: Observation::Missing,
            },
        });
        let (payload, checksum) = bytes.split_at_mut(PAYLOAD_SIZE);
        payload.get_mut(..4).expect("session bytes").fill(0);
        checksum.copy_from_slice(&crc32(payload).to_le_bytes());
        assert_eq!(decode_record(bytes), Err(FormatError::InvalidRecord));
    }

    #[test]
    fn version_one_record_matches_stable_wire_fixture() {
        let bytes = [
            7, 0, 0, 0, 21, 205, 91, 7, 0, 0, 0, 0, 1, 1, 32, 3, 1, 131, 255, 1, 148, 17, 233, 78,
            57, 86,
        ];
        let stored = StoredSample {
            session: SessionId::new(7).expect("nonzero session"),
            sample: Sample {
                at: Instant(123_456_789),
                observation: Observation::Reading(Reading {
                    co2: Measurement::Valid(Co2::from_ppm(800).expect("valid CO2")),
                    temperature: Measurement::Valid(
                        Temperature::from_centi_celsius(-125).expect("valid temperature"),
                    ),
                    humidity: Measurement::Valid(
                        Humidity::from_centipercent(4500).expect("valid humidity"),
                    ),
                }),
            },
        };
        assert_eq!(encode_record(stored), bytes);
        assert_eq!(decode_record(bytes), Ok(stored));
    }

    #[test]
    fn format_has_known_checksum_and_version() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        assert_eq!(decode_header(encode_header(42)), Ok(42));
        assert_eq!(
            decode_header(*b"PAQH\x02\0\0\0\0"),
            Err(FormatError::UnsupportedVersion(2))
        );
        assert_eq!(
            decode_header([0; HEADER_SIZE]),
            Err(FormatError::InvalidHeader)
        );
    }
}
