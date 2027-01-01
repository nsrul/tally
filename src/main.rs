fn setup(cx: &mut coffee::Cx) {
    tally::start(cx);
}

coffee::app!(before: || coffee::accessory(), setup);
