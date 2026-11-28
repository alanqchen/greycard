use super::*;

/// The columns kept are read by field, an unknown one passed over, at
/// most six, and none known is the first four.
#[test]
fn kept_columns_are_read_by_field() {
    let read = columns_from(&["iso".into(), "nonsense".into(), "camera".into()]);
    assert_eq!(read, [Facet::Iso, Facet::Camera]);
    assert_eq!(columns_from(&[]), FIRST);
    assert_eq!(columns_from(&["nonsense".into()]), FIRST);
    let many: Vec<String> = Facet::ALL.iter().map(|f| f.field().to_string()).collect();
    assert_eq!(columns_from(&many).len(), MOST);
}
