use std::path::Path;

use byte_unit::{Byte, UnitType};
use rust_decimal::Decimal;

const NO_CHANGE: &str = "-------";

pub struct SizeReport {
    before_total: u64,
    after_total: u64,
    expected: usize,
    printed: usize,
}

impl SizeReport {
    pub fn new(expected: usize) -> Self {
        Self {
            before_total: 0,
            after_total: 0,
            expected,
            printed: 0,
        }
    }

    pub fn print(&mut self, before: u64, after: u64, archive: &Path) {
        self.printed += 1;
        self.before_total += before;
        self.after_total += after;
        let change = match saved_percent(before, after) {
            Some(percent) => format!("{percent:>6}%"),
            None => NO_CHANGE.to_owned(),
        };
        let width = self.expected.to_string().len();
        println!(
            "({:>width$}/{})\t{change}\t{}",
            self.printed,
            self.expected,
            archive.display()
        );
    }

    pub fn print_total(&self) {
        if self.printed == 0 {
            return;
        }
        match saved_percent(self.before_total, self.after_total) {
            Some(percent) => {
                let saved = Byte::from_u64(self.before_total.abs_diff(self.after_total))
                    .get_appropriate_unit(UnitType::Binary);
                println!(
                    "Total: {percent}% ({}{saved:.1})",
                    if self.after_total > self.before_total {
                        "-"
                    } else {
                        ""
                    }
                );
            }
            None => println!("Total: -"),
        }
    }
}

fn saved_percent(before: u64, after: u64) -> Option<String> {
    if before == after || before == 0 {
        return None;
    }
    let saved = Decimal::from(before) - Decimal::from(after);
    let percent = (saved.abs() * Decimal::ONE_HUNDRED / Decimal::from(before)).round_dp(2);
    Some(format!(
        "{}{}{percent:.2}",
        if percent.is_zero() { "<" } else { "" },
        if after > before { "-" } else { "" }
    ))
}
