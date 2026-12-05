//! Who is at the other end of a TCP connection on this machine: the process that owns it,
//! and the program it runs. Asked of Windows, not of the peer: a program can say anything
//! about itself, but not which process holds its socket.

use std::{
    ffi::c_void,
    mem::size_of,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::PathBuf,
};

use anyhow::{Context, Result, bail, ensure};
use windows::Win32::{
    Foundation::{ERROR_INSUFFICIENT_BUFFER, NO_ERROR},
    NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCP6TABLE_OWNER_PID, MIB_TCPROW_OWNER_PID, MIB_TCPTABLE_OWNER_PID, TCP_TABLE_CLASS,
        TCP_TABLE_OWNER_PID_CONNECTIONS, TCP_TABLE_OWNER_PID_LISTENER,
    },
    Networking::WinSock::{AF_INET, AF_INET6},
    System::Threading::PROCESS_QUERY_LIMITED_INFORMATION,
};

use crate::process::Process;

/// The process at the other end of a connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Peer {
    pub pid: u32,
    /// The program it runs. For a script, that is its interpreter.
    pub path: PathBuf,
}

/// The process that holds the other end of a connection this process accepted: `peer` is
/// the address it connected from, `local` the one it connected to. Both ends are on this
/// machine. Ask while the connection is open: its port is somebody else's afterwards.
pub fn of_connection(peer: SocketAddr, local: SocketAddr) -> Result<Peer> {
    ensure!(peer.ip().is_loopback() && local.ip().is_loopback(), "{peer} is not a connection within this machine");
    let pid = match (peer.ip(), local.ip()) {
        (IpAddr::V4(_), IpAddr::V4(_)) => owner_v4(peer, local)?,
        (IpAddr::V6(_), IpAddr::V6(_)) => owner_v6(peer, local)?,
        _ => bail!("{peer} and {local} are not addresses of one kind"),
    };
    let pid = pid.with_context(|| format!("Windows knows no connection from {peer}"))?;
    let process = Process::open(pid, PROCESS_QUERY_LIMITED_INFORMATION).with_context(|| format!("cannot look at process {pid}"))?;
    let path = process.image_path().map_err(|e| anyhow::anyhow!("cannot tell which program process {pid} runs: {}", e.root_cause()))?;
    Ok(Peer { pid, path })
}

/// The process that listens on `127.0.0.1:<port>`, if one does. Every socket that could
/// take a connection to it counts: one bound to that address, to every IPv4 address of
/// the machine, or to every IPv6 one (which takes IPv4 too, unless it says otherwise).
/// Should more than one process listen so, which of them a connection reaches is not
/// known: [`Listener::Several`], though a socket of every IPv6 address may take no IPv4.
pub fn listener(port: u16) -> Result<Listener> {
    let table_v4 = table(u32::from(AF_INET.0), TCP_TABLE_OWNER_PID_LISTENER)?;
    // SAFETY: `table_v4` holds a whole MIB_TCPTABLE_OWNER_PID, as `rows` checks before it reads.
    let rows_v4: &[MIB_TCPROW_OWNER_PID] = unsafe { rows(&table_v4) }?;
    let table_v6 = table(u32::from(AF_INET6.0), TCP_TABLE_OWNER_PID_LISTENER)?;
    // SAFETY: `table_v6` holds a whole MIB_TCP6TABLE_OWNER_PID, as `rows` checks before it reads.
    let rows_v6: &[MIB_TCP6ROW_OWNER_PID] = unsafe { rows(&table_v6) }?;
    let v4 = rows_v4.iter().filter(|row| {
        let address = row.dwLocalAddr.to_ne_bytes();
        port_of(row.dwLocalPort) == port && (address == [127, 0, 0, 1] || address == [0, 0, 0, 0])
    });
    // `::`, and the IPv4 addresses above as IPv6 spells them (`::ffff:127.0.0.1`).
    let taking_v4 = [[0; 16], Ipv4Addr::LOCALHOST.to_ipv6_mapped().octets(), Ipv4Addr::UNSPECIFIED.to_ipv6_mapped().octets()];
    let v6 = rows_v6.iter().filter(|row| port_of(row.dwLocalPort) == port && taking_v4.contains(&row.ucLocalAddr));
    let mut pids: Vec<u32> = v4.map(|row| row.dwOwningPid).chain(v6.map(|row| row.dwOwningPid)).collect();
    pids.sort_unstable();
    pids.dedup();
    Ok(match pids[..] {
        [] => Listener::Nobody,
        [pid] => Listener::One(pid),
        _ => Listener::Several(pids),
    })
}

/// Who listens on a port of `127.0.0.1`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Listener {
    Nobody,
    One(u32),
    /// These processes, by their ids.
    Several(Vec<u32>),
}

/// Whether a process is a child of this one, or a child of a child: what this process
/// started, its webview among it.
pub fn descends_from_this_process(pid: u32) -> Result<bool> {
    let parents = crate::process::parents()?;
    let this = std::process::id();
    let mut current = pid;
    // A short chain: the webview's processes are two steps down. Bounded, as Windows can
    // hand out the id of a parent that ended to a process that came later.
    for _ in 0..8 {
        match parents.get(&current) {
            Some(&parent) if parent == this => return Ok(true),
            Some(&parent) if parent != 0 && parent != current => current = parent,
            _ => return Ok(false),
        }
    }
    Ok(false)
}

/// A port as a row of the table has it: in network byte order, in the low half.
fn port_of(raw: u32) -> u16 {
    u16::from_be(raw as u16)
}

fn owner_v4(peer: SocketAddr, local: SocketAddr) -> Result<Option<u32>> {
    let (IpAddr::V4(from), IpAddr::V4(to)) = (peer.ip(), local.ip()) else { unreachable!("both were seen to be IPv4") };
    let table = table(u32::from(AF_INET.0), TCP_TABLE_OWNER_PID_CONNECTIONS)?;
    // SAFETY: `table` holds a whole MIB_TCPTABLE_OWNER_PID, as `rows` checks before it reads.
    let rows: &[MIB_TCPROW_OWNER_PID] = unsafe { rows(&table) }?;
    // The connection as the peer's end has it: from its address to ours.
    let found = rows.iter().find(|row| {
        row.dwLocalAddr.to_ne_bytes() == from.octets()
            && port_of(row.dwLocalPort) == peer.port()
            && row.dwRemoteAddr.to_ne_bytes() == to.octets()
            && port_of(row.dwRemotePort) == local.port()
    });
    Ok(found.map(|row| row.dwOwningPid))
}

fn owner_v6(peer: SocketAddr, local: SocketAddr) -> Result<Option<u32>> {
    let (IpAddr::V6(from), IpAddr::V6(to)) = (peer.ip(), local.ip()) else { unreachable!("both were seen to be IPv6") };
    let table = table(u32::from(AF_INET6.0), TCP_TABLE_OWNER_PID_CONNECTIONS)?;
    // SAFETY: `table` holds a whole MIB_TCP6TABLE_OWNER_PID, as `rows` checks before it reads.
    let rows: &[MIB_TCP6ROW_OWNER_PID] = unsafe { rows(&table) }?;
    let found = rows.iter().find(|row| {
        row.ucLocalAddr == from.octets()
            && port_of(row.dwLocalPort) == peer.port()
            && row.ucRemoteAddr == to.octets()
            && port_of(row.dwRemotePort) == local.port()
    });
    Ok(found.map(|row| row.dwOwningPid))
}

/// The TCP connections (or the listening sockets) of this machine with the processes
/// that own them, as Windows writes the table for a family of addresses. In `u32`s,
/// which is how its rows align.
fn table(family: u32, class: TCP_TABLE_CLASS) -> Result<Vec<u32>> {
    let mut size = 0u32;
    // The table grows while it is asked for: asked again with what it needs by then.
    for _ in 0..8 {
        let mut buffer = vec![0u32; (size as usize).div_ceil(size_of::<u32>())];
        let target = (!buffer.is_empty()).then(|| buffer.as_mut_ptr().cast::<c_void>());
        // SAFETY: `target` is valid for `size` bytes (or absent, with a size of 0), and
        // `size` is a valid in-out pointer.
        let status = unsafe { GetExtendedTcpTable(target, &mut size, false, family, class, 0) };
        if status == NO_ERROR.0 && target.is_some() {
            return Ok(buffer);
        }
        ensure!(status == ERROR_INSUFFICIENT_BUFFER.0 || status == NO_ERROR.0, "Windows does not list its connections (error {status})");
    }
    bail!("the list of connections keeps growing")
}

/// The rows of a table: a count in its first `u32`, then that many rows.
///
/// # Safety
/// `Row` must be the row type of the table that was asked for, made of `u32`s and bytes.
unsafe fn rows<Row>(table: &[u32]) -> Result<&[Row]> {
    // Both table types start with the count and have their first row right after it, at
    // the offset of the `table` field; the two are laid out alike up to there.
    let first = const {
        let first = std::mem::offset_of!(MIB_TCPTABLE_OWNER_PID, table);
        assert!(first == std::mem::offset_of!(MIB_TCP6TABLE_OWNER_PID, table));
        first
    };
    const {
        let first = std::mem::offset_of!(MIB_TCPTABLE_OWNER_PID, table);
        assert!(std::mem::align_of::<Row>() <= std::mem::align_of::<u32>() && first % std::mem::align_of::<Row>() == 0);
    };
    let count = *table.first().context("Windows listed no connections at all")? as usize;
    let bytes = std::mem::size_of_val(table);
    let end = count.checked_mul(size_of::<Row>()).and_then(|rows| rows.checked_add(first));
    ensure!(end.is_some_and(|end| end <= bytes), "the list of connections is shorter than it says");
    // SAFETY: the range was just checked to lie within `table`, which is aligned for `u32`;
    // the rows need no more (checked when this is compiled), and are what Windows wrote
    // there (the caller says so).
    Ok(unsafe { std::slice::from_raw_parts(table.as_ptr().cast::<u8>().add(first).cast::<Row>(), count) })
}

#[cfg(test)]
mod tests {
    use std::net::{TcpListener, TcpStream};

    use super::*;

    fn connected(address: &str) -> (TcpStream, TcpStream) {
        let listener = TcpListener::bind(address).unwrap();
        let ours = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (theirs, _) = listener.accept().unwrap();
        (ours, theirs)
    }

    #[test]
    fn the_peer_of_a_connection_is_the_process_that_made_it() {
        for address in ["127.0.0.1:0", "[::1]:0"] {
            // Both ends are this process: the one it finds is the test itself.
            let (_ours, theirs) = connected(address);
            let peer = of_connection(theirs.peer_addr().unwrap(), theirs.local_addr().unwrap()).unwrap();
            assert_eq!(peer.pid, std::process::id(), "{address}");
            assert_eq!(peer.path.file_name(), std::env::current_exe().unwrap().file_name(), "{address}");
        }
    }

    #[test]
    fn the_listener_of_a_port_is_the_process_that_listens() {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = socket.local_addr().unwrap().port();
        assert_eq!(listener(port).unwrap(), Listener::One(std::process::id()));
        // Listening on every IPv6 address as well is still the one process.
        let also = TcpListener::bind(("::", port)).unwrap();
        assert_eq!(listener(port).unwrap(), Listener::One(std::process::id()));
        drop((socket, also));
        assert_eq!(super::listener(port).unwrap(), Listener::Nobody);
    }

    #[test]
    fn this_process_does_not_descend_from_itself_but_its_child_does() {
        assert!(!descends_from_this_process(std::process::id()).unwrap());
        let mut child = std::process::Command::new("cmd").args(["/c", "ping -n 3 127.0.0.1 > nul"]).spawn().unwrap();
        assert!(descends_from_this_process(child.id()).unwrap());
        child.kill().ok();
        child.wait().ok();
    }

    #[test]
    fn a_connection_that_is_not_there_has_no_peer() {
        let (ours, theirs) = connected("127.0.0.1:0");
        let (peer, local) = (theirs.peer_addr().unwrap(), theirs.local_addr().unwrap());
        drop((ours, theirs));
        // Nothing connects from port 1 of this machine to there.
        let nobody = SocketAddr::new(peer.ip(), 1);
        assert!(of_connection(nobody, local).is_err());
        assert!(of_connection("10.0.0.1:5".parse().unwrap(), local).is_err());
    }
}
