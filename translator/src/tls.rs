//! PE32+ TLS directory inventory. Callback VAs are translated to RVAs but
//! never invoked here; static TLS allocation/index patching remains unsupported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TlsDirectory {
 pub raw_data_start_va:u64, pub raw_data_end_va:u64, pub index_va:u64,
 pub callbacks_va:u64, pub zero_fill:u32, pub characteristics:u32,
 pub callback_rvas:Vec<u32>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TlsError { Truncated, InvalidImageRange, CallbackOutsideImage, TooManyCallbacks }

pub fn parse_tls_directory(image:&[u8], image_base:u64, directory_rva:u32, max_callbacks:usize)->Result<Option<TlsDirectory>,TlsError>{
 if directory_rva==0{return Ok(None);}
 let r=directory_rva as usize;
 let b=image.get(r..r.checked_add(40).ok_or(TlsError::Truncated)?).ok_or(TlsError::Truncated)?;
 let q=|n:usize|u64::from_le_bytes(b[n..n+8].try_into().unwrap());
 let raw_data_start_va=q(0);let raw_data_end_va=q(8);let index_va=q(16);let callbacks_va=q(24);
 let zero_fill=u32::from_le_bytes(b[32..36].try_into().unwrap());
 let characteristics=u32::from_le_bytes(b[36..40].try_into().unwrap());
 let end=image_base.checked_add(image.len() as u64).ok_or(TlsError::InvalidImageRange)?;
 let to_rva=|va:u64|->Result<usize,TlsError>{if va<image_base||va>=end{Err(TlsError::InvalidImageRange)}else{Ok((va-image_base) as usize)}};
 let mut callback_rvas=Vec::new();
 if callbacks_va!=0 {
  let mut at=to_rva(callbacks_va)?; loop {
   let slot=image.get(at..at.checked_add(8).ok_or(TlsError::Truncated)?).ok_or(TlsError::Truncated)?;
   let va=u64::from_le_bytes(slot.try_into().unwrap()); if va==0{break;}
   if callback_rvas.len()>=max_callbacks{return Err(TlsError::TooManyCallbacks);}
   let rva=va.checked_sub(image_base).filter(|x|*x<image.len() as u64).ok_or(TlsError::CallbackOutsideImage)?;
   callback_rvas.push(rva as u32); at+=8;
  }
 }
 if raw_data_start_va!=0 && raw_data_end_va!=0 {
  if raw_data_end_va<raw_data_start_va{return Err(TlsError::InvalidImageRange);}
  let _=to_rva(raw_data_start_va)?; let _=to_rva(raw_data_end_va-1)?;
 }
 if index_va!=0{let _=to_rva(index_va)?;}
 Ok(Some(TlsDirectory{raw_data_start_va,raw_data_end_va,index_va,callbacks_va,zero_fill,characteristics,callback_rvas}))
}

#[cfg(test)]
mod tests{
 use super::*;
 #[test] fn absent_tls_directory_is_none(){assert_eq!(parse_tls_directory(&[],0x1000,0,8),Ok(None));}
 #[test] fn rejects_truncated_tls_directory(){assert_eq!(parse_tls_directory(&[0;20],0x1000,0,8),Err(TlsError::Truncated));}
}
