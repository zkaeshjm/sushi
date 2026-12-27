struct Token {
    id: i64,
}

impl Drop for Token {
    fn drop(&mut self) {
        if self.id % 500_000 == 0 {
            println!("{}", self.id);
        }
    }
}

enum Slot {
    Filled(Token),
    Vacant,
}

fn main() {
    let mut total: i64 = 0;
    for i in 0..=1_999_999i64 {
        let mut slot = Slot::Filled(Token { id: i });
        if i % 2 == 0 {
            slot = Slot::Vacant;
        }
        match slot {
            Slot::Filled(token) => {
                let local = token;
                std::hint::black_box(&local);
                total = total.wrapping_add(1);
            }
            Slot::Vacant => total = total.wrapping_add(2),
        }
    }
    println!("{total}");
}
