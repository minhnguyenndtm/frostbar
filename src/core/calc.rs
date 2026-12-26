const MAX_DEPTH: usize = 32;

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
            _ => None,
        }
    }

    fn parse_number(&mut self) -> Option<f64> {
        self.skip_ws();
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

pub fn eval_expr(expr: &str) -> Option<String> {
    let mut parser = Parser::new(expr);
    let val = parser.parse_expr()?;
    parser.skip_ws();
    if parser.pos != parser.chars.len() {
        return None;
    }
    format_result(val)
}

#[cfg(test)]
mod tests {
    use super::eval_expr;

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
    }

    #[test]
    fn bounds_recursion_depth() {
        let parens = format!("{}1{}", "(".repeat(40), ")".repeat(40));
        assert_eq!(eval_expr(&parens), None);
        let unary = format!("{}1", "-".repeat(40));
        assert_eq!(eval_expr(&unary), None);
    }
}
