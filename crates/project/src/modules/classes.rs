/// What Roblox declares about its classes.
pub trait Classes {
    /// Returns whether `game:GetService` provides a class.
    fn is_service(&self, class: &str) -> bool;

    /// Returns whether a class or one it extends has a property, method, or event.
    fn has_member(&self, class: &str, name: &str) -> bool;
}
