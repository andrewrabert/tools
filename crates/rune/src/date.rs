//! Dates and times of day, one type for each kind that TOML has.

use std::cmp::Ordering;

use jiff::Span;
use jiff::fmt::strtime::BrokenDownTime;
use jiff::fmt::temporal;
use jiff::tz::TimeZone;
use rune::alloc::fmt::TryWrite;
use rune::runtime::{Formatter, Protocol, Value, VmResult};
use rune::{Any, ContextError, Module, vm_panic, vm_write};

use crate::error::Error;

/// A moment, as a date and time with the offset from UTC.
#[derive(Any, Clone, PartialEq, Eq, PartialOrd, Ord)]
#[rune(item = ::date)]
struct Zoned(jiff::ZonedDateTime);

/// A date and time, wherever that is.
#[derive(Any, Clone, PartialEq, Eq, PartialOrd, Ord)]
#[rune(item = ::date)]
struct DateTime(jiff::civil::DateTime);

#[derive(Any, Clone, PartialEq, Eq, PartialOrd, Ord)]
#[rune(item = ::date)]
struct Date(jiff::civil::Date);

/// A time of day.
#[derive(Any, Clone, PartialEq, Eq, PartialOrd, Ord)]
#[rune(item = ::date)]
struct Time(jiff::civil::Time);

/// What every type of this module can do.
macro_rules! common {
    ($type:ident, $what:literal) => {
        impl $type {
            #[rune::function(keep, path = Self::parse)]
            fn parse(text: &str) -> Result<Self, Error> {
                Self::read(text).map_err(|source| Error::Date {
                    text: text.to_owned(),
                    what: $what,
                    source,
                })
            }

            #[rune::function(keep)]
            fn format(&self, format: &str) -> VmResult<String> {
                match self.parts().to_string(format) {
                    Ok(text) => VmResult::Ok(text),
                    Err(error) => {
                        vm_panic!(format!("{format:?} cannot format {}: {error}", $what))
                    }
                }
            }

            #[rune::function(keep, protocol = DISPLAY_FMT)]
            fn display(&self, formatter: &mut Formatter) -> VmResult<()> {
                vm_write!(formatter, "{}", self.text())
            }

            #[rune::function(keep, protocol = DEBUG_FMT)]
            fn debug(&self, formatter: &mut Formatter) -> VmResult<()> {
                vm_write!(formatter, "{}", self.text())
            }

            #[rune::function(keep, protocol = PARTIAL_EQ)]
            fn partial_equals(&self, other: &Self) -> bool {
                self == other
            }

            #[rune::function(keep, protocol = EQ)]
            fn equals(&self, other: &Self) -> bool {
                self == other
            }

            #[rune::function(keep, protocol = PARTIAL_CMP)]
            fn partial_compare(&self, other: &Self) -> Option<Ordering> {
                self.partial_cmp(other)
            }

            #[rune::function(keep, protocol = CMP)]
            fn compare(&self, other: &Self) -> Ordering {
                self.cmp(other)
            }

            fn install(module: &mut Module) -> Result<(), ContextError> {
                module.ty::<Self>()?;
                module.function_meta(Self::parse__meta)?;
                module.function_meta(Self::format__meta)?;
                module.function_meta(Self::display__meta)?;
                module.function_meta(Self::debug__meta)?;
                module.function_meta(Self::partial_equals__meta)?;
                module.function_meta(Self::equals__meta)?;
                module.function_meta(Self::partial_compare__meta)?;
                module.function_meta(Self::compare__meta)?;
                Ok(())
            }
        }
    };
}

common!(Zoned, "a date and time with an offset");
common!(DateTime, "a date and time");
common!(Date, "a date");
common!(Time, "a time");

impl Zoned {
    /// With a time zone in brackets, or only an offset.
    fn read(text: &str) -> Result<Self, jiff::Error> {
        if let Ok(zoned) = text.parse() {
            return Ok(Self(zoned));
        }
        let timestamp = text.parse::<jiff::Timestamp>()?;
        let zone = temporal::Pieces::parse(text)?
            .to_numeric_offset()
            .map_or(TimeZone::UTC, TimeZone::fixed);
        Ok(Self(timestamp.to_zoned_datetime(zone)))
    }

    fn parts(&self) -> BrokenDownTime {
        BrokenDownTime::from(&self.0)
    }

    fn text(&self) -> String {
        if *self.0.time_zone() == TimeZone::UTC {
            self.0.timestamp().to_string()
        } else {
            self.0
                .timestamp()
                .display_with_offset(self.0.offset())
                .to_string()
        }
    }

    #[rune::function(keep, path = Self::now)]
    fn now() -> Self {
        Self(jiff::ZonedDateTime::now())
    }

    #[rune::function(keep, path = Self::from_timestamp)]
    fn from_timestamp(seconds: i64) -> Result<Self, Error> {
        let timestamp = jiff::Timestamp::from_second(seconds).map_err(Error::DateRange)?;
        Ok(Self(timestamp.to_zoned_datetime(TimeZone::system())))
    }

    #[rune::function(keep)]
    fn timestamp(&self) -> i64 {
        self.0.timestamp().as_second()
    }

    #[rune::function(keep)]
    fn date(&self) -> Date {
        Date(self.0.date())
    }

    #[rune::function(keep)]
    fn time(&self) -> Time {
        Time(self.0.time())
    }

    #[rune::function(keep)]
    fn add_days(&self, days: i64) -> Result<Self, Error> {
        Span::new()
            .try_days(days)
            .and_then(|span| self.0.checked_add(span))
            .map(Self)
            .map_err(Error::DateRange)
    }

    #[rune::function(keep)]
    fn add_seconds(&self, seconds: i64) -> Result<Self, Error> {
        self.0
            .checked_add(jiff::SignedDuration::from_secs(seconds))
            .map(Self)
            .map_err(Error::DateRange)
    }

    #[rune::function(keep)]
    fn seconds_until(&self, other: &Self) -> i64 {
        self.0.duration_until(&other.0).as_secs()
    }
}

impl DateTime {
    fn read(text: &str) -> Result<Self, jiff::Error> {
        text.parse().map(Self)
    }

    fn parts(&self) -> BrokenDownTime {
        BrokenDownTime::from(self.0)
    }

    fn text(&self) -> String {
        self.0.to_string()
    }

    #[rune::function(keep)]
    fn date(&self) -> Date {
        Date(self.0.date())
    }

    #[rune::function(keep)]
    fn time(&self) -> Time {
        Time(self.0.time())
    }
}

impl Date {
    fn read(text: &str) -> Result<Self, jiff::Error> {
        text.parse().map(Self)
    }

    fn parts(&self) -> BrokenDownTime {
        BrokenDownTime::from(self.0)
    }

    fn text(&self) -> String {
        self.0.to_string()
    }

    #[rune::function(keep)]
    fn add_days(&self, days: i64) -> Result<Self, Error> {
        Span::new()
            .try_days(days)
            .and_then(|span| self.0.checked_add(span))
            .map(Self)
            .map_err(Error::DateRange)
    }

    #[rune::function(keep)]
    fn days_until(&self, other: &Self) -> i64 {
        self.0.duration_until(other.0).as_hours() / 24
    }
}

impl Time {
    fn read(text: &str) -> Result<Self, jiff::Error> {
        text.parse().map(Self)
    }

    fn parts(&self) -> BrokenDownTime {
        BrokenDownTime::from(self.0)
    }

    fn text(&self) -> String {
        self.0.to_string()
    }
}

/// The standard text of a value that is of one of these types.
pub fn text(value: &Value) -> Option<String> {
    let zoned = value.borrow_ref::<Zoned>().map(|zoned| zoned.text());
    zoned
        .or_else(|_| value.borrow_ref::<DateTime>().map(|both| both.text()))
        .or_else(|_| value.borrow_ref::<Date>().map(|date| date.text()))
        .or_else(|_| value.borrow_ref::<Time>().map(|time| time.text()))
        .ok()
}

/// The value for a date of a TOML file.
pub fn from_toml(datetime: &toml::value::Datetime) -> Result<Value, Error> {
    let text = datetime.to_string();
    let value = match (datetime.date, datetime.time, datetime.offset) {
        (_, _, Some(_)) => Value::new(Zoned::parse(&text)?),
        (Some(_), Some(_), None) => Value::new(DateTime::parse(&text)?),
        (Some(_), None, None) => Value::new(Date::parse(&text)?),
        (None, _, None) => Value::new(Time::parse(&text)?),
    };
    Ok(value?)
}

/// Dates and times.
#[rune::module(::date)]
pub fn module() -> Result<Module, ContextError> {
    let mut module = Module::from_meta(self::module_meta)?;
    Zoned::install(&mut module)?;
    module.function_meta(Zoned::now__meta)?;
    module.function_meta(Zoned::from_timestamp__meta)?;
    module.function_meta(Zoned::timestamp__meta)?;
    module.function_meta(Zoned::date__meta)?;
    module.function_meta(Zoned::time__meta)?;
    module.function_meta(Zoned::add_days__meta)?;
    module.function_meta(Zoned::add_seconds__meta)?;
    module.function_meta(Zoned::seconds_until__meta)?;
    DateTime::install(&mut module)?;
    module.function_meta(DateTime::date__meta)?;
    module.function_meta(DateTime::time__meta)?;
    Date::install(&mut module)?;
    module.function_meta(Date::add_days__meta)?;
    module.function_meta(Date::days_until__meta)?;
    module.field_function(&Protocol::GET, "year", |date: &Date| {
        i64::from(date.0.year())
    })?;
    module.field_function(&Protocol::GET, "month", |date: &Date| {
        i64::from(date.0.month())
    })?;
    module.field_function(&Protocol::GET, "day", |date: &Date| i64::from(date.0.day()))?;
    Time::install(&mut module)?;
    module.field_function(&Protocol::GET, "hour", |time: &Time| {
        i64::from(time.0.hour())
    })?;
    module.field_function(&Protocol::GET, "minute", |time: &Time| {
        i64::from(time.0.minute())
    })?;
    module.field_function(&Protocol::GET, "second", |time: &Time| {
        i64::from(time.0.second())
    })?;
    Ok(module)
}
