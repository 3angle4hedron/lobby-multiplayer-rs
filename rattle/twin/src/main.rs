//! Differential oracle for the Rattle core: reads one `TOUCH1` request line on
//! stdin and writes the response, exactly as `../core/src/main.rt` does.

use lobby_policy_twin::{respond_bytes, MAX_INPUT};
use std::io::{self, Read, Write};

fn main() -> io::Result<()> {
    let mut buf: Vec<u8> = Vec::new();
    io::stdin().take((MAX_INPUT + 1) as u64).read_to_end(&mut buf)?;
    let response = respond_bytes(&buf);
    let mut out = io::stdout();
    out.write_all(response.as_bytes())?;
    out.flush()
}
