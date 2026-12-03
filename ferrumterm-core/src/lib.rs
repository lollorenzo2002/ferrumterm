//! FerrumTerm core library.

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    #[test]
    fn test_uuid_v4_is_not_nil() {
        let id = Uuid::new_v4();
        assert!(!id.is_nil());
    }
}
