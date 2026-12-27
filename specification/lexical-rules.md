# Lexical rules

**Status:** Normative for Sushi 0.1-draft.

## 1. Encoding and input

1. Source files are UTF-8. A leading UTF-8 BOM (U+FEFF) is skipped. Invalid UTF-8 is
   a compile-time error.
2. The only whitespace characters outside literals and comments are U+0020 SPACE,
   U+0009 TAB, U+000D CR and U+000A LF. They separate tokens and are otherwise
   insignificant; the language has no newline tokens and no significant indentation.
3. Identifiers and keywords are ASCII. Non-ASCII characters are allowed only inside
   text literals and comments (and are errors elsewhere).

## 2. Comments

- `#` outside a literal or block comment starts a line comment that ends at LF or EOF.
- `#*` starts a block comment that ends at the first `*#`. Block comments do **not**
  nest. An unterminated block comment is an error at the opening `#*`.
- `##` starts a documentation comment attached to the next top-level declaration;
  the rest of the line is the doc text. Consecutive `##` lines form one doc block.
  Doc comments are ignored by the compiler except for the documentation generator.
- `#* ... *#` is not a doc comment even if it appears directly before a declaration.

## 3. Identifiers

```
identifier = ( letter | "_" ) , { letter | digit | "_" } ;
letter     = "A".."Z" | "a".."z" ;
digit      = "0".."9" ;
```

- Identifiers are case-sensitive and may not be a reserved word (section 5).
- The single character `_` is not a valid identifier.
- `number` is a **contextual word**, not a reserved word: it lexes as an identifier
  and is accepted as the second word of the integer type names `whole number`,
  `natural number` and `small whole number`. It remains available as an ordinary
  identifier elsewhere (for example a loop variable named `number`).
- Conventions (not enforced): `UpperCamelCase` for structures, choices, contracts and
  type parameters; `snake_case` for functions, variables, fields and choice cases;
  `UPPER_SNAKE_CASE` for constants.

## 4. Literals

### 4.1 Integer literals

```
integer_literal = decimal_integer | hex_integer ;
decimal_integer = digit , { digit | "_" } ;
hex_integer     = "0x" | "0X" , hex_digit , { hex_digit | "_" } ;
```

Underscores may appear between digits but not at the end and not doubled; the exact
rule is enforced by the compiler (`1_000` and `0xFF_FF` are valid; `1__0`, `_1`, `1_`
are not literals). There are no binary/octal literals and no integer suffixes.

An integer literal is type-polymorphic while type checking: it adopts the expected
integer type if its value is representable in that type, otherwise it defaults to
`whole number` if the value is representable there; a literal that does not fit the
expected type (or does not fit `whole number` when unconstrained) is a compile-time
error. The unary word `minus` applied to an integer literal produces the negated
value (including the minimum value of a signed type, e.g. `minus 9223372036854775808`
for `whole number`).

### 4.2 Decimal literals

```
decimal_literal = digit , { digit | "_" } , "." , digit , { digit | "_" } ,
                  [ ( "e" | "E" ) , [ "+" | "-" ] , digit , { digit | "_" } ] ;
```

A decimal literal always has a decimal point and digits on both sides. Its type is
`decimal` (IEEE-754 binary64); it may be checked against an expected `decimal` only
(no implicit conversion to or from integers). Overflow to infinity is a compile-time
error for a literal; underflow rounds according to IEEE-754.

### 4.3 Truth and unit values

`true` and `false` are literals of type `truth`. `nothing` is the unique value of type
`nothing`. `none` is the empty value of `option of T` (its type argument comes from
the expected type). These words are reserved.

### 4.4 Text literals

```
text_literal = '"' , { text_character | escape_sequence | unicode_escape } , '"' ;
escape_sequence = "\\" , ( "\\" | '"' | "n" | "r" | "t" | "0" ) ;
unicode_escape  = "\\u{" , hex_digit , [ hex_digit ] , [ hex_digit ] ,
                  [ hex_digit ] , [ hex_digit ] , [ hex_digit ] , "}" ;
```

- A text literal is a sequence of Unicode scalar values enclosed in double quotes.
  Literal line breaks are not allowed inside a text literal; use `\n`.
- Escapes: `\\` backslash, `\"` double quote, `\n` line feed, `\r` carriage return,
  `\t` tab, `\0` U+0000, and `\u{H...}` for a Unicode scalar value (1–6 hex digits,
  not a surrogate, at most U+10FFFF).
- The type of a text literal is `text` (owned UTF-8). There is no string
  interpolation and no raw-string syntax in v0.1.

## 5. Reserved words

The following words are reserved and cannot be identifiers. They are grouped here for
readability; the list is exhaustive for v0.1 (102 words plus `Self`).

- **Declarations and modules:** `choice`, `constant`, `contract`, `define`,
  `external`, `for`, `function`, `implement`, `module`, `private`, `public`,
  `structure`, `use`.
- **Types:** `array`, `borrowed`, `box`, `byte`, `changing`, `decimal`, `function`,
  `list`, `map`, `natural`, `nothing`, `option`, `owning`, `pointer`, `raw`,
  `result`, `Self`, `shared`, `small`, `text`, `truth`, `whole`.
- **Parameters and receivers:** `and`, `as`, `following`, `from`, `giving`, `of`,
  `this`, `with`.
- **Statements and control flow:** `attempt`, `back`, `case`, `continue`, `each`,
  `end`, `give`, `guarded`, `in`, `inspect`, `moving`, `otherwise`, `region`, `remember`,
  `repeat`, `repeating`, `scratch`, `set`, `show`, `stop`, `taking`, `to`, `unsafe`,
  `when`, `while`, `within`.
- **Literals:** `none`, `false`, `some`, `success`, `failure`, `true`.
- **Operators and phrases:** `address`, `at`, `bitwise`, `by`, `convert`, `divided`,
  `equal`, `exclusive`, `greater`, `into`, `is`, `joined`, `least`, `left`, `less`,
  `load`, `minus`, `modulo`, `most`, `multiplied`, `not`, `null`, `or`, `plus`,
  `right`, `shifted`, `store`, `than`, `unbox`.

The word `number` is not reserved (section 3). Aliases from other languages (`let`,
`var`, `func`, `return`, `else`, `match`, `try`, `class`, `struct`, `enum`, `trait`,
`interface`) are **not** keywords; using them where Sushi expects a keyword produces
ordinary syntax/type errors (Phase 2 adds targeted notes suggesting the canonical
keyword).

## 6. Keywords versus phrases

- The lexer emits identifiers and keyword tokens separately, but multi-word
  constructs (`whole number`, `give back`, `is not equal to`, `stop repeating`,
  `shifted left by`, `bitwise exclusive or`, `for each`, ...) are recognized by the
  parser as consecutive keyword tokens (plus the contextual word `number` in integer
  type names). There are no multi-word tokens in the lexer.
- Longest valid phrase wins in expression contexts by grammar precedence
  (`is not equal to` is one comparison operator, not `is` followed by something).
- `bitwise not` is a unary operator; `bitwise and`, `bitwise or` and
  `bitwise exclusive or` are binary operators.

## 7. Punctuation and other tokens

The punctuation tokens are:

```
(  )  [  ]  ,  .  =  :  #
```

`#` is handled as a comment introducer (section 2) and never appears as a syntactic
token. `+`, `-`, `*`, `/`, `%`, `<`, `>`, `!`, `&`, `|`, `;`, `{`, `}`, `'`, `?`,
`@`, `$`, `~`, `^` and backtick are **not** Sushi tokens in v0.1; outside literals and
comments they produce a lexical error with a hint to the English keyword (for example
`+` suggests `plus`). EOF is the final token.

## 8. Lexical errors

The lexer reports, with exact spans:

| Error | Example |
| --- | --- |
| Unknown character | `+`, `@`, non-ASCII outside text/comment |
| Unterminated text literal or invalid escape | `"abc`, `"\q"`, `"\u{D800}"` |
| Unterminated block comment | `#* ...` |
| Malformed number | `1__0`, `0x`, `1.`, `.5`, `1e` |
| Invalid identifier | `_` used alone |
| Reserved word used as identifier | `remember when = 1` |

After a lexical error the lexer continues at the next plausible token boundary so the
parser can report additional errors. Lexing never panics, loops forever, or reads out
of bounds on arbitrary input (tested by fuzzing from Phase 2).
