//! ICE-TCP (RFC 6544) with RFC 4571 framing: each packet is preceded by its
//! length as a 16-bit big-endian number. Used where UDP can't get through,
//! e.g. behind a TCP-only proxy such as Railway's.

use std::net::SocketAddr;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

pub enum TcpEvent {
    Open { peer: SocketAddr, tx: UnboundedSender<Vec<u8>> },
    Data { peer: SocketAddr, data: Vec<u8> },
    Closed { peer: SocketAddr },
}

pub async fn serve(listener: TcpListener, events: UnboundedSender<TcpEvent>) {
    loop {
        match listener.accept().await {
            Ok((stream, peer)) => {
                tracing::debug!(%peer, "ice-tcp connection");
                let _ = stream.set_nodelay(true);
                tokio::spawn(conn(stream, peer, events.clone()));
            }
            Err(e) => {
                tracing::debug!("tcp accept: {e}");
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
        }
    }
}

async fn conn(stream: TcpStream, peer: SocketAddr, events: UnboundedSender<TcpEvent>) {
    let (mut rd, mut wr) = stream.into_split();
    let (tx, mut rx) = unbounded_channel::<Vec<u8>>();
    if events.send(TcpEvent::Open { peer, tx }).is_err() {
        return;
    }
    let writer = tokio::spawn(async move {
        let mut out = Vec::with_capacity(2048);
        while let Some(p) = rx.recv().await {
            out.clear();
            out.extend_from_slice(&(p.len() as u16).to_be_bytes());
            out.extend_from_slice(&p);
            // Batch whatever else is already queued into the same write.
            while let Ok(p) = rx.try_recv() {
                out.extend_from_slice(&(p.len() as u16).to_be_bytes());
                out.extend_from_slice(&p);
            }
            if wr.write_all(&out).await.is_err() {
                return;
            }
        }
    });
    let mut len = [0u8; 2];
    loop {
        if rd.read_exact(&mut len).await.is_err() {
            break;
        }
        let n = u16::from_be_bytes(len) as usize;
        let mut data = vec![0; n];
        if rd.read_exact(&mut data).await.is_err() {
            break;
        }
        if events.send(TcpEvent::Data { peer, data }).is_err() {
            break;
        }
    }
    writer.abort();
    let _ = events.send(TcpEvent::Closed { peer });
}
