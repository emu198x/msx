//! Preserve eight unchanged v10 boards, and continue the two without v10 states.
#[path = "common/board_baseline.rs"]
mod baseline;
#[test]
fn eight_v10_boards_and_two_later_ones_continue_exactly() {
    baseline::all(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../test-data/msx/board-split-v10"),
        false,
    )
    .expect("original states and complete native output");
}
