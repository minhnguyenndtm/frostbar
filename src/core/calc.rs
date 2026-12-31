const MAX_DEPTH: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalcResult {
    pub value: String,
    pub alt: Option<String>,
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
    depth: usize,
}

impl Parser {
    fn new(input: &str) -> Self {
        Self {
            chars: input.chars().collect(),
            pos: 0,
            depth: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.chars.len() && self.chars[self.pos].is_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<char> {
        self.skip_ws();
        self.chars.get(self.pos).copied()
    }

    fn parse_expr(&mut self) -> Option<f64> {
        let mut lhs = self.parse_term()?;
        loop {
            match self.peek() {
                Some('+') => {
                    self.pos += 1;
                    lhs = finite(lhs + self.parse_term()?)?;
                }
                Some('-') => {
                    self.pos += 1;
                    lhs = finite(lhs - self.parse_term()?)?;
                }
                _ => break,
            }
        }
        finite(lhs)
    }

    fn parse_term(&mut self) -> Option<f64> {
        let mut lhs = self.parse_unary()?;
        loop {
            match self.peek() {
                Some('*') => {
                    self.pos += 1;
                    lhs = finite(lhs * self.parse_unary()?)?;
                }
                Some('/') => {
                    self.pos += 1;
                    let rhs = self.parse_unary()?;
                    if rhs == 0.0 {
                        return None;
                    }
                    lhs = finite(lhs / rhs)?;
                }
                Some('%') => {
                    self.pos += 1;
                    let rhs = self.parse_unary()?;
                    if rhs == 0.0 {
                        return None;
                    }
                    lhs = finite(lhs % rhs)?;
                }
                _ => break,
            }
        }
        finite(lhs)
    }

    fn parse_unary(&mut self) -> Option<f64> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            self.depth -= 1;
            return None;
        }
        let result = match self.peek() {
            Some('+') => {
                self.pos += 1;
                self.parse_unary()
            }
            Some('-') => {
                self.pos += 1;
                self.parse_unary().map(|v| -v)
            }
            _ => self.parse_power(),
        };
        self.depth -= 1;
        result
    }

    fn parse_power(&mut self) -> Option<f64> {
        let base = self.parse_primary()?;
        if self.peek() == Some('^') {
            self.pos += 1;
            let exp = self.parse_unary()?;
            finite(base.powf(exp))
        } else {
            Some(base)
        }
    }

    fn parse_primary(&mut self) -> Option<f64> {
        match self.peek()? {
            '(' => {
                self.pos += 1;
                let val = self.parse_expr()?;
                if self.peek() != Some(')') {
                    return None;
                }
                self.pos += 1;
                Some(val)
            }
            c if c.is_ascii_digit() || c == '.' => self.parse_number(),
            c if c.is_ascii_alphabetic() => self.parse_ident(),
            _ => None,
        }
    }

    fn parse_ident(&mut self) -> Option<f64> {
        self.skip_ws();
        let start = self.pos;
        while let Some(&c) = self.chars.get(self.pos) {
            if c.is_ascii_alphanumeric() || c == '_' {
                self.pos += 1;
            } else {
                break;
            }
        }
        let name: String = self.chars[start..self.pos]
            .iter()
            .collect::<String>()
            .to_ascii_lowercase();
        if self.peek() != Some('(') {
            return match name.as_str() {
                "pi" => Some(std::f64::consts::PI),
                "e" => Some(std::f64::consts::E),
                _ => None,
            };
        }
        self.pos += 1; // consume '('
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            self.depth -= 1;
            return None;
        }
        let mut args = Vec::with_capacity(2);
        if self.peek() != Some(')') {
            loop {
                args.push(self.parse_expr()?);
                match self.peek() {
                    Some(',') => {
                        self.pos += 1;
                    }
                    Some(')') => break,
                    _ => {
                        self.depth -= 1;
                        return None;
                    }
                }
            }
        }
        if self.peek() != Some(')') {
            self.depth -= 1;
            return None;
        }
        self.pos += 1; // consume ')'
        self.depth -= 1;
        let res = match (name.as_str(), args.as_slice()) {
            ("sqrt", &[x]) => x.sqrt(),
            ("abs", &[x]) => x.abs(),
            ("sin", &[x]) => x.sin(),
            ("cos", &[x]) => x.cos(),
            ("tan", &[x]) => x.tan(),
            ("log", &[x]) if x > 0.0 => x.log10(),
            ("ln", &[x]) if x > 0.0 => x.ln(),
            ("round", &[x]) => x.round(),
            ("floor", &[x]) => x.floor(),
            ("ceil", &[x]) => x.ceil(),
            ("pow", &[a, b]) => a.powf(b),
            ("root", &[x, n]) if n != 0.0 => {
                if x < 0.0 && n.rem_euclid(2.0) == 1.0 {
                    -(-x).powf(1.0 / n)
                } else {
                    x.powf(1.0 / n)
                }
            }
            ("logn", &[x, base]) if x > 0.0 && base > 0.0 && (base - 1.0).abs() > 1e-12 => {
                x.ln() / base.ln()
            }
            _ => return None,
        };
        finite(res)
    }

    fn parse_number(&mut self) -> Option<f64> {
        self.skip_ws();
        if self.chars.get(self.pos) == Some(&'0') {
            if let Some(&prefix) = self.chars.get(self.pos + 1) {
                let radix = match prefix {
                    'x' | 'X' => Some(16),
                    'b' | 'B' => Some(2),
                    'o' | 'O' => Some(8),
                    _ => None,
                };
                if let Some(r) = radix {
                    self.pos += 2;
                    let start = self.pos;
                    while let Some(&c) = self.chars.get(self.pos) {
                        if c.is_digit(r) || c == '_' {
                            self.pos += 1;
                        } else {
                            break;
                        }
                    }
                    let digits: String = self.chars[start..self.pos]
                        .iter()
                        .copied()
                        .filter(|&c| c != '_')
                        .collect();
                    if digits.is_empty() {
                        return None;
                    }
                    let val = u64::from_str_radix(&digits, r).ok()?;
                    return finite(val as f64);
                }
            }
        }
        let start = self.pos;
        let mut seen_dot = false;
        let mut seen_digit = false;
        while let Some(&c) = self.chars.get(self.pos) {
            if c.is_ascii_digit() {
                seen_digit = true;
                self.pos += 1;
            } else if c == '.' && !seen_dot {
                seen_dot = true;
                self.pos += 1;
            } else {
                break;
            }
        }
        if !seen_digit {
            return None;
        }
        let text: String = self.chars[start..self.pos].iter().collect();
        let val: f64 = text.parse().ok()?;
        finite(val)
    }
}

fn finite(val: f64) -> Option<f64> {
    if val.is_finite() {
        Some(val)
    } else {
        None
    }
}

fn format_result(val: f64) -> Option<String> {
    if !val.is_finite() {
        return None;
    }
    let rounded = val.round();
    if (val - rounded).abs() < 1e-9 && val.abs() < 1e15 {
        let n = rounded as i64;
        let n = if n == 0 { 0 } else { n };
        Some(n.to_string())
    } else {
        let formatted = format!("{val:.6}");
        let trimmed = formatted.trim_end_matches('0').trim_end_matches('.');
        let trimmed = if trimmed == "-0" { "0" } else { trimmed };
        Some(trimmed.to_string())
    }
}

fn eval_f64(expr: &str) -> Option<f64> {
    let mut parser = Parser::new(expr);
    let val = parser.parse_expr()?;
    parser.skip_ws();
    if parser.pos != parser.chars.len() {
        return None;
    }
    finite(val)
}

pub fn eval_expr(expr: &str) -> Option<String> {
    format_result(eval_f64(expr)?)
}

pub fn eval_expr_rich(expr: &str) -> Option<CalcResult> {
    let val = eval_f64(expr)?;
    let value = format_result(val)?;
    let rounded = val.round();
    let alt = if (val - rounded).abs() < 1e-9 && (0.0..=1_000_000_000_000.0).contains(&val) {
        let n = rounded as u64;
        if n <= 0xFFFF {
            Some(format!("hex: 0x{n:X} · bin: 0b{n:b}"))
        } else {
            Some(format!("hex: 0x{n:X}"))
        }
    } else {
        None
    };
    Some(CalcResult { value, alt })
}

/// Returns `true` when `expr` looks like an intentional math expression suitable for
/// auto-calc in `PaletteMode::All` (never matches plain numbers like `"1"`..`"6"` or words).
pub fn looks_like_math_expr(expr: &str) -> bool {
    let t = expr.trim();
    if t.is_empty() {
        return false;
    }
    let lower = t.to_ascii_lowercase();
    if lower.contains("0x") || lower.contains("0b") || lower.contains("0o") {
        return true;
    }
    for kw in [
        "sqrt(", "abs(", "sin(", "cos(", "tan(", "log(", "ln(", "round(", "floor(", "ceil(",
        "pow(", "root(", "logn(",
    ] {
        if lower.contains(kw) {
            return true;
        }
    }
    if lower == "pi" {
        return true;
    }
    let has_digit = lower.chars().any(|c| c.is_ascii_digit());
    let has_op = lower
        .chars()
        .any(|c| matches!(c, '+' | '-' | '*' | '/' | '%' | '^'));
    has_digit && (has_op || lower.contains('('))
}

#[cfg(test)]
mod tests {
    use super::{eval_expr, eval_expr_rich, looks_like_math_expr};

    #[test]
    fn precedence_and_parentheses() {
        assert_eq!(eval_expr("2+3*4").as_deref(), Some("14"));
        assert_eq!(eval_expr("(2+3)*4").as_deref(), Some("20"));
        assert_eq!(eval_expr(" 2 + 3 * 4 ").as_deref(), Some("14"));
    }

    #[test]
    fn unary_and_power() {
        assert_eq!(eval_expr("-5+2").as_deref(), Some("-3"));
        assert_eq!(eval_expr("2^3^2").as_deref(), Some("512"));
        assert_eq!(eval_expr("2^-3").as_deref(), Some("0.125"));
        assert_eq!(eval_expr("+7").as_deref(), Some("7"));
        assert_eq!(eval_expr("-0").as_deref(), Some("0"));
    }

    #[test]
    fn floats_and_modulo() {
        assert_eq!(eval_expr("1/4").as_deref(), Some("0.25"));
        assert_eq!(eval_expr("10/4").as_deref(), Some("2.5"));
        assert_eq!(eval_expr("7%3").as_deref(), Some("1"));
    }

    #[test]
    fn functions_constants_and_radices() {
        assert_eq!(eval_expr("sqrt(144)").as_deref(), Some("12"));
        assert_eq!(eval_expr("abs(-7.5)").as_deref(), Some("7.5"));
        assert_eq!(eval_expr("sin(0) + cos(0) + tan(0)").as_deref(), Some("1"));
        assert_eq!(eval_expr("log(1000)").as_deref(), Some("3"));
        assert_eq!(eval_expr("ln(e)").as_deref(), Some("1"));
        assert_eq!(eval_expr("logn(8, 2)").as_deref(), Some("3"));
        assert_eq!(eval_expr("root(27, 3)").as_deref(), Some("3"));
        assert_eq!(eval_expr("root(-8, 3)").as_deref(), Some("-2"));
        assert_eq!(eval_expr("root(-8, -3)").as_deref(), Some("-0.5"));
        assert_eq!(eval_expr("root(-8, -2^63)"), None);
        assert_eq!(eval_expr("root(-8, -2^64)"), None);
        assert_eq!(eval_expr("pow(2, 10)").as_deref(), Some("1024"));
        assert_eq!(
            eval_expr("round(2.6) + floor(2.9) + ceil(2.1)").as_deref(),
            Some("8")
        );
        assert_eq!(eval_expr("round(pi * 100) / 100").as_deref(), Some("3.14"));
        assert_eq!(eval_expr("0xff + 0b1010 + 0o10").as_deref(), Some("273"));
        assert_eq!(eval_expr("0xFF").as_deref(), Some("255"));

        let rich = eval_expr_rich("0xff").expect("rich calc");
        assert_eq!(rich.value, "255");
        assert_eq!(rich.alt.as_deref(), Some("hex: 0xFF · bin: 0b11111111"));

        let big = eval_expr_rich("70000").expect("big calc");
        assert_eq!(big.alt.as_deref(), Some("hex: 0x11170"));
        assert_eq!(eval_expr_rich("1/4").expect("float").alt, None);
    }

    #[test]
    fn auto_calc_detection_avoids_plain_numbers_and_words() {
        assert!(!looks_like_math_expr(""));
        assert!(!looks_like_math_expr("1"));
        assert!(!looks_like_math_expr("6"));
        assert!(!looks_like_math_expr("2026"));
        assert!(!looks_like_math_expr("chrome"));
        assert!(!looks_like_math_expr("explorer"));

        assert!(looks_like_math_expr("2+2"));
        assert!(looks_like_math_expr("250*1.1"));
        assert!(looks_like_math_expr("sqrt(144)"));
        assert!(looks_like_math_expr("0xff"));
        assert!(looks_like_math_expr("0b1010"));
        assert!(looks_like_math_expr("pi"));
    }

    #[test]
    fn rejects_invalid_input() {
        assert_eq!(eval_expr(""), None);
        assert_eq!(eval_expr("   "), None);
        assert_eq!(eval_expr("1/0"), None);
        assert_eq!(eval_expr("1%0"), None);
        assert_eq!(eval_expr("2+"), None);
        assert_eq!(eval_expr("()"), None);
        assert_eq!(eval_expr("abc"), None);
        assert_eq!(eval_expr("2 3"), None);
        assert_eq!(eval_expr("(2+3"), None);
        assert_eq!(eval_expr("9^9^9"), None);
        assert_eq!(eval_expr("0x"), None);
        assert_eq!(eval_expr("0b2"), None);
        assert_eq!(eval_expr("sqrt(-1)"), None);
        assert_eq!(eval_expr("log(0)"), None);
        assert_eq!(eval_expr("logn(10, 1)"), None);
        assert_eq!(eval_expr("unknown(1)"), None);
    }

    #[test]
    fn bounds_recursion_depth() {
        let parens = format!("{}1{}", "(".repeat(40), ")".repeat(40));
        assert_eq!(eval_expr(&parens), None);
        let unary = format!("{}1", "-".repeat(40));
        assert_eq!(eval_expr(&unary), None);
    }
}
