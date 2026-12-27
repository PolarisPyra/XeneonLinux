// Keep monitor discovery and all blocking DDC traffic off GPUI's event loop.
use super::{
    Action, Response,
    device::{self, MAX, Result},
};
use std::{
    ffi::{c_char, c_void},
    ptr::null_mut,
    sync::mpsc::*,
    time::Duration,
};

type Ptr = *mut c_void;
#[link(name = "ddcutil")]
unsafe extern "C" {
    fn ddca_create_mfg_model_sn_display_identifier(
        m: *const c_char,
        model: *const c_char,
        sn: *const c_char,
        id: *mut Ptr,
    ) -> i32;
    fn ddca_free_display_identifier(id: Ptr) -> i32;
    fn ddca_get_display_ref(id: Ptr, d: *mut Ptr) -> i32;
    fn ddca_open_display2(d: Ptr, wait: bool, h: *mut Ptr) -> i32;
    fn ddca_close_display(h: Ptr) -> i32;
    fn ddca_set_non_table_vcp_value2(h: Ptr, code: u8, hi: u8, lo: u8) -> i32;
    fn ddca_get_non_table_vcp_value(h: Ptr, code: u8, value: *mut [u8; 4]) -> i32;
}
fn check(rc: i32) -> Result<()> {
    if rc == 0 {
        Ok(())
    } else {
        Err(format!("Edge DDC error {rc}. Refresh to reconnect."))
    }
}
struct Edge(Ptr);
impl Edge {
    fn open() -> Result<Self> {
        let (mut id, mut d, mut h) = (null_mut(), null_mut(), null_mut());
        // All opaque handles stay on this thread. The library owns the display reference.
        unsafe {
            check(ddca_create_mfg_model_sn_display_identifier(
                c"CRX".as_ptr(),
                c"XENEON EDGE".as_ptr(),
                std::ptr::null(),
                &mut id,
            ))?;
            let rc = ddca_get_display_ref(id, &mut d);
            ddca_free_display_identifier(id);
            check(rc)?;
            check(ddca_open_display2(d, false, &mut h))?;
        }
        Ok(Self(h))
    }
    fn write(&self, i: usize, v: u16) -> Result<()> {
        if i >= 6 || v > MAX[i] {
            return Err("Invalid slider value".into());
        }
        let code = u8::from_str_radix(device::CODES[i], 16).unwrap();
        // The unverified variant avoids a round trip per pointer event.
        unsafe { check(ddca_set_non_table_vcp_value2(self.0, code, 0, v as u8)) }
    }
    fn write_vcp(&self, code: u8, v: u16) -> Result<()> {
        unsafe { check(ddca_set_non_table_vcp_value2(self.0, code, 0, v as u8)) }
    }
    fn read_vcp(&self, code: u8) -> Result<u16> {
        let mut raw = [0; 4];
        unsafe {
            check(ddca_get_non_table_vcp_value(self.0, code, &mut raw))?;
        }
        Ok(u16::from_be_bytes([raw[2], raw[3]]))
    }
    fn switch_power(&self, on: bool) -> Result<()> {
        self.write_vcp(0xD6, if on { 1 } else { 4 })?;
        for wait in [0, 60, 100, 150, 200, 300, 400, 600, 800] {
            if wait > 0 {
                std::thread::sleep(Duration::from_millis(wait));
            }
            if let Ok(v) = self.read_vcp(0xD6)
                && ((on && v == 1) || (!on && (2..=5).contains(&v)))
            {
                return Ok(());
            }
        }
        Err("Power change unconfirmed".into())
    }
    fn verify(&self, i: usize, v: u16) -> Result<()> {
        let code = u8::from_str_radix(device::CODES[i], 16).unwrap();
        let mut raw = [0; 4]; // DDCA_Non_Table_Vcp_Value: mh, ml, sh, sl
        unsafe {
            check(ddca_get_non_table_vcp_value(self.0, code, &mut raw))?;
        }
        if u16::from_be_bytes([raw[2], raw[3]]) == v {
            Ok(())
        } else {
            Err("Display rejected a change. Refresh to check.".into())
        }
    }
}
impl Drop for Edge {
    fn drop(&mut self) {
        unsafe {
            ddca_close_display(self.0);
        }
    }
}

#[derive(Clone, Copy)]
pub enum Job {
    Set(usize, u16, u64),
    Command(Action),
}
pub enum Reply {
    Done(Response),
    Power(Result<bool>),
    Synced(u64, Result<()>),
}

fn merge(job: Job, pending: &mut [Option<u16>; 6], seq: &mut u64) -> Option<Action> {
    match job {
        Job::Command(a) => Some(a),
        Job::Set(i, v, n) => {
            pending[i] = Some(v);
            *seq = n;
            None
        }
    }
}

pub fn worker(rx: Receiver<Job>, tx: Sender<Reply>) {
    while let Ok(job) = rx.recv() {
        let mut pending = [None; 6];
        let mut seq = 0;
        let mut command = merge(job, &mut pending, &mut seq);
        if command.is_none() {
            let mut touched = [None; 6];
            let status = (|| {
                let edge = Edge::open()?;
                loop {
                    // Drain only up to a command boundary so Refresh and profiles remain ordered.
                    while command.is_none()
                        && let Ok(next) = rx.try_recv()
                    {
                        command = merge(next, &mut pending, &mut seq);
                    }
                    for (i, val) in pending.iter_mut().enumerate() {
                        if let Some(v) = val.take()
                            && touched[i] != Some(v)
                        {
                            edge.write(i, v)?;
                            touched[i] = Some(v);
                        }
                    }
                    if command.is_some() {
                        break;
                    }
                    match rx.recv_timeout(Duration::from_millis(140)) {
                        Ok(next) => command = merge(next, &mut pending, &mut seq),
                        Err(_) => break,
                    }
                }
                for (i, v) in touched.into_iter().enumerate() {
                    if let Some(v) = v {
                        edge.verify(i, v)?;
                    }
                }
                Ok(())
            })();
            let _ = tx.send(Reply::Synced(seq, status));
        }
        if let Some(a) = command {
            if let Action::Power(on) = a {
                let result = Edge::open().and_then(|edge| edge.switch_power(on).map(|()| on));
                let _ = tx.send(Reply::Power(result));
                continue;
            }
            let result = super::run(a);
            let warm = matches!(a, Action::Read) && matches!(result, Ok(Some(_)));
            let _ = tx.send(Reply::Done(result));
            if warm {
                let _ = Edge::open();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn burst() {
        let mut p = [None; 6];
        let mut n = 0;
        for i in 0..1000 {
            merge(Job::Set(i % 2, (i % 101) as u16, i as u64), &mut p, &mut n);
        }
        assert_eq!(p, [Some(89), Some(90), None, None, None, None]);
        assert_eq!(n, 999);
        assert!(matches!(
            merge(Job::Command(Action::Read), &mut p, &mut n),
            Some(Action::Read)
        ));
    }
}
