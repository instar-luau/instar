use std::io;

use process_wrap::tokio::ChildWrapper;

use super::Error;

pub(super) fn interrupted(is_cancelled: &dyn Fn() -> bool) -> Result<(), Error> {
    if is_cancelled() {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}

pub(super) async fn stop(child: &mut dyn ChildWrapper) -> io::Result<()> {
    let termination = child.start_kill();
    let reaping = child.wait().await;

    if let Err(source) = termination
        && source.kind() != io::ErrorKind::InvalidInput
    {
        return Err(source);
    }

    reaping?;

    Ok(())
}
