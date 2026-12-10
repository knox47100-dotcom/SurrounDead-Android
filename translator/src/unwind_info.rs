//! Bounded parser for Windows x64 UNWIND_INFO records.
//! Decodes operation slots for analysis only; no OS unwind registration or
//! exception dispatch is performed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnwindCode { pub code_offset:u8, pub operation:u8, pub info:u8, pub extra:u16 }
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnwindInfo {
    pub version:u8, pub flags:u8, pub prolog_size:u8, pub code_count:u8,
    pub frame_register:u8, pub frame_offset:u8, pub codes:Vec<UnwindCode>,
    pub handler_or_chain_rva:Option<u32>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnwindError { Truncated, UnsupportedVersion, InvalidFlags, TooManyCodes }

pub fn parse_unwind_info(image:&[u8], rva:usize, max_codes:usize)->Result<UnwindInfo,UnwindError>{
    let h=image.get(rva..rva.checked_add(4).ok_or(UnwindError::Truncated)?).ok_or(UnwindError::Truncated)?;
    let version=h[0]&7; let flags=h[0]>>3;
    if version!=1 && version!=2{return Err(UnwindError::UnsupportedVersion);}
    if flags&!7!=0 || (flags&4!=0 && flags&3!=0){return Err(UnwindError::InvalidFlags);}
    let count=h[2] as usize;
    if count>max_codes{return Err(UnwindError::TooManyCodes);}
    let slots_end=rva.checked_add(4).and_then(|x|x.checked_add(count.checked_mul(2)?)).ok_or(UnwindError::Truncated)?;
    let slots=image.get(rva+4..slots_end).ok_or(UnwindError::Truncated)?;
    let mut codes=Vec::new(); let mut i=0;
    while i<count {
        let a=slots[i*2]; let b=slots[i*2+1]; let op=b&15; let info=b>>4;
        let extra=match op { 1 if info==0=>{i+=1; *slots.get(i*2+1).ok_or(UnwindError::Truncated)? as u16},
            1 if info==1=>{let lo=*slots.get(i*2+1).ok_or(UnwindError::Truncated)?; let hi=*slots.get(i*2+3).ok_or(UnwindError::Truncated)?; i+=2; u16::from_le_bytes([lo,hi])},
            4|8=>{i+=1; *slots.get(i*2+1).ok_or(UnwindError::Truncated)? as u16},
            5|9=>{let lo=*slots.get(i*2+1).ok_or(UnwindError::Truncated)?; let hi=*slots.get(i*2+3).ok_or(UnwindError::Truncated)?; i+=2; u16::from_le_bytes([lo,hi])},
            _=>0 };
        codes.push(UnwindCode{code_offset:a,operation:op,info,extra}); i+=1;
    }
    let aligned=(count+1)&!1;
    let trailer=rva.checked_add(4+aligned*2).ok_or(UnwindError::Truncated)?;
    let handler_or_chain_rva=if flags&3!=0 {
        let b=image.get(trailer..trailer+4).ok_or(UnwindError::Truncated)?;
        Some(u32::from_le_bytes(b.try_into().unwrap()))
    } else {None};
    Ok(UnwindInfo{version,flags,prolog_size:h[1],code_count:count as u8,
        frame_register:h[3]&15,frame_offset:h[3]>>4,codes,handler_or_chain_rva})
}

#[cfg(test)]
mod tests{
 use super::*;
 #[test] fn parses_simple_push_nonvol_unwind_code(){
  // Version 1, one slot, PUSH_NONVOL RBX at prolog offset 1.
  let b=[1,1,1,0,1,0x30,0,0];
  let u=parse_unwind_info(&b,0,8).unwrap();
  assert_eq!(u.version,1); assert_eq!(u.codes[0].operation,0); assert_eq!(u.codes[0].info,3);
 }
 #[test] fn rejects_truncated_and_unsupported_records(){
  assert_eq!(parse_unwind_info(&[1,0],0,8),Err(UnwindError::Truncated));
  assert_eq!(parse_unwind_info(&[7,0,0,0],0,8),Err(UnwindError::UnsupportedVersion));
 }
}
