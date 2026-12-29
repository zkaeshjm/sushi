#[derive(Clone, Copy)]
struct Pair<A, B> {
    first: A,
    second: B,
}

enum Maybe<T> {
    Empty,
    Full(T),
}

fn identity<T>(value: T) -> T {
    value
}

fn swap_pair<A, B>(pair: Pair<A, B>) -> Pair<B, A> {
    Pair {
        first: pair.second,
        second: pair.first,
    }
}

fn wrap<T>(value: T) -> Maybe<T> {
    Maybe::Full(value)
}

fn unwrap_or<T: Copy>(fallback: T, value: &Maybe<T>) -> T {
    match value {
        Maybe::Empty => fallback,
        Maybe::Full(inner) => *inner,
    }
}

fn main() {
    let mut acc: i64 = 0;
    for i in 0..=2_999_999i64 {
        let pair = Pair {
            first: i,
            second: i + 1,
        };
        let swapped = swap_pair(pair);
        let wrapped: Maybe<i64> = wrap(identity(swapped.first));
        let value = unwrap_or(0, &wrapped);
        acc += value;
    }
    println!("{acc}");
}
