//! Bounded, read-only IoStore UCAS partition reader. Decryption and decompression are task 2.
use crate::iostore_toc::{IoStoreCompressedBlock, IoStoreToc};
use std::fmt;
pub const MAX_IOSTORE_PARTITIONS:u32=1024;
pub const MAX_COMPRESSED_CHUNK_READ:u64=256*1024*1024;
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub enum IoStoreReadError{InvalidPartitionLayout,ChunkIndexOutOfRange,ChunkRangeOverflow,BlockRangeOverflow,BlockOutsidePartitions,PartitionIndexOutOfRange,PartitionReadFailed,ChunkReadLimitExceeded,AllocationFailed}
impl fmt::Display for IoStoreReadError{fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{write!(f,"{:?}",self)}}
impl std::error::Error for IoStoreReadError{}
/// Random-access read-only view of the base .ucas and its _sN partitions.
pub trait IoStorePartitionSource{
 fn partition_count(&self)->u32;
 fn partition_len(&self,partition:u32)->Option<u64>;
 fn read_exact_at(&self,partition:u32,offset:u64,output:&mut[u8])->Result<(),IoStoreReadError>;
}
#[derive(Debug,Clone,PartialEq,Eq)]
pub struct IoStoreChunkBlock{pub block_index:usize,pub block_offset:u64,pub chunk_offset:u64,pub chunk_length:u64,pub compressed:Vec<u8>,pub descriptor:IoStoreCompressedBlock}
#[derive(Debug,Clone,PartialEq,Eq)]
pub struct IoStoreChunkPayload{pub chunk_index:usize,pub uncompressed_length:u64,pub blocks:Vec<IoStoreChunkBlock>,pub compressed_bytes_read:u64}
fn locate(offset:u64,partition_size:u64)->Result<(u32,u64),IoStoreReadError>{
 if partition_size==0{return Err(IoStoreReadError::InvalidPartitionLayout)}
 if partition_size==u64::MAX{return Ok((0,offset))}
 Ok((u32::try_from(offset/partition_size).map_err(|_|IoStoreReadError::PartitionIndexOutOfRange)?,offset%partition_size))
}
fn read_partitioned<S:IoStorePartitionSource>(s:&S,size:u64,count:u32,offset:u64,out:&mut[u8])->Result<(),IoStoreReadError>{
 let(mut logical,mut done)=(offset,0usize);
 while done<out.len(){
  let(p,local)=locate(logical,size)?;
  if p>=count||p>=s.partition_count(){return Err(IoStoreReadError::PartitionIndexOutOfRange)}
  let len=s.partition_len(p).ok_or(IoStoreReadError::PartitionIndexOutOfRange)?;
  if local>=len{return Err(IoStoreReadError::BlockOutsidePartitions)}
  let capacity=if size==u64::MAX{len-local}else{(size-local).min(len-local)};
  let n=usize::try_from(capacity.min((out.len()-done)as u64)).map_err(|_|IoStoreReadError::BlockRangeOverflow)?;
  if n==0{return Err(IoStoreReadError::BlockOutsidePartitions)}
  s.read_exact_at(p,local,&mut out[done..done+n])?;
  done+=n;logical=logical.checked_add(n as u64).ok_or(IoStoreReadError::BlockRangeOverflow)?;
 }
 Ok(())
}
/// Finds a TOC chunk by its complete 12-byte identity.
pub fn find_iostore_chunk_index(toc: &IoStoreToc, id: &crate::iostore_toc::IoStoreChunkId) -> Option<usize> {
    toc.chunks.iter().position(|candidate| candidate == id)
}

/// Identity-based variant for callers that have an Unreal FIoChunkId rather
/// than an array index. Unknown IDs fail closed.
pub fn read_iostore_chunk_by_id<S: IoStorePartitionSource>(
    toc: &IoStoreToc,
    source: &S,
    id: &crate::iostore_toc::IoStoreChunkId,
) -> Result<IoStoreChunkPayload, IoStoreReadError> {
    let index = find_iostore_chunk_index(toc, id).ok_or(IoStoreReadError::ChunkIndexOutOfRange)?;
    read_iostore_chunk(toc, source, index)
}

/// Reads full compressed blocks intersecting a chunk. Returned overlap metadata
/// is used by task 2 to decompress blocks and assemble the chunk's byte range.
pub fn read_iostore_chunk<S:IoStorePartitionSource>(toc:&IoStoreToc,source:&S,chunk_index:usize)->Result<IoStoreChunkPayload,IoStoreReadError>{
 if chunk_index>=toc.chunk_ranges.len()||chunk_index>=toc.chunks.len(){return Err(IoStoreReadError::ChunkIndexOutOfRange)}
 let h=&toc.header;
 if h.partition_count==0||h.partition_count>MAX_IOSTORE_PARTITIONS||source.partition_count()<h.partition_count||h.partition_size==0{return Err(IoStoreReadError::InvalidPartitionLayout)}
 let r=&toc.chunk_ranges[chunk_index];
 let end=r.offset.checked_add(r.length).ok_or(IoStoreReadError::ChunkRangeOverflow)?;
 let(mut stream,mut total)=(0u64,0u64);
 let mut result=Vec::new();
 for(i,b)in toc.compression_blocks.iter().enumerate(){
  let block_end=stream.checked_add(u64::from(b.uncompressed_size)).ok_or(IoStoreReadError::ChunkRangeOverflow)?;
  let a=r.offset.max(stream);let z=end.min(block_end);
  if a<z{
   total=total.checked_add(u64::from(b.compressed_size)).ok_or(IoStoreReadError::BlockRangeOverflow)?;
   if total>MAX_COMPRESSED_CHUNK_READ{return Err(IoStoreReadError::ChunkReadLimitExceeded)}
   let physical_end=b.offset.checked_add(u64::from(b.compressed_size)).ok_or(IoStoreReadError::BlockRangeOverflow)?;
   if h.partition_size!=u64::MAX&&physical_end>u64::from(h.partition_count).checked_mul(h.partition_size).ok_or(IoStoreReadError::BlockRangeOverflow)?{return Err(IoStoreReadError::BlockOutsidePartitions)}
   let mut bytes=Vec::new();bytes.try_reserve_exact(b.compressed_size as usize).map_err(|_|IoStoreReadError::AllocationFailed)?;bytes.resize(b.compressed_size as usize,0);
   read_partitioned(source,h.partition_size,h.partition_count,b.offset,&mut bytes)?;
   result.push(IoStoreChunkBlock{block_index:i,block_offset:a-stream,chunk_offset:a-r.offset,chunk_length:z-a,compressed:bytes,descriptor:b.clone()});
  }
  stream=block_end;if stream>=end{break}
 }
 let covered=result.iter().try_fold(0u64,|n,b|n.checked_add(b.chunk_length).ok_or(IoStoreReadError::ChunkRangeOverflow))?;
 if covered!=r.length{return Err(IoStoreReadError::BlockOutsidePartitions)}
 Ok(IoStoreChunkPayload{chunk_index,uncompressed_length:r.length,blocks:result,compressed_bytes_read:total})
}
#[cfg(test)]mod tests{
 use super::*;use crate::iostore_toc::{IoStoreChunkId,IoStoreChunkRange,IoStoreTocHeader};
 struct Mem(Vec<Vec<u8>>);
 impl IoStorePartitionSource for Mem{
  fn partition_count(&self)->u32{self.0.len()as u32}
  fn partition_len(&self,p:u32)->Option<u64>{self.0.get(p as usize).map(|v|v.len()as u64)}
  fn read_exact_at(&self,p:u32,o:u64,out:&mut[u8])->Result<(),IoStoreReadError>{let v=self.0.get(p as usize).ok_or(IoStoreReadError::PartitionIndexOutOfRange)?;let a=o as usize;let b=a.checked_add(out.len()).ok_or(IoStoreReadError::BlockRangeOverflow)?;out.copy_from_slice(v.get(a..b).ok_or(IoStoreReadError::BlockOutsidePartitions)?);Ok(())}
 }
 fn toc(pc:u32,ps:u64,r:Vec<IoStoreChunkRange>,b:Vec<IoStoreCompressedBlock>)->IoStoreToc{
  IoStoreToc{header:IoStoreTocHeader{version:3,entry_count:r.len()as u32,compressed_block_count:b.len()as u32,compressed_block_entry_size:12,compression_method_name_count:0,compression_method_name_length:0,compression_block_size:65536,directory_index_size:0,partition_count:pc,container_id:0,encryption_key_guid:[0;16],container_flags:0,encryption_method:0,perfect_hash_seed_count:0,partition_size:ps,chunks_without_perfect_hash_count:0},chunks:(0..r.len()).map(|i|IoStoreChunkId{id:i as u64,index:0,chunk_type:0}).collect(),chunk_ranges:r,perfect_hash_seeds:vec![],chunks_without_perfect_hash:vec![],compression_blocks:b,compression_method_names:vec![],directory_index:vec![],parsed_bytes:0}
 }
 fn b(o:u64,c:u32,u:u32)->IoStoreCompressedBlock{IoStoreCompressedBlock{offset:o,compressed_size:c,uncompressed_size:u,compression_method_index:0}}
 #[test]fn resolves_chunk_identity_and_reads_by_id(){let t=toc(1,u64::MAX,vec![IoStoreChunkRange{offset:0,length:4}],vec![b(0,4,4)]);let d=Mem(vec![b"data".to_vec()]);let id=t.chunks[0].clone();assert_eq!(find_iostore_chunk_index(&t,&id),Some(0));assert_eq!(read_iostore_chunk_by_id(&t,&d,&id).unwrap().blocks[0].compressed,b"data");let unknown=crate::iostore_toc::IoStoreChunkId{id:99,index:0,chunk_type:0};assert_eq!(read_iostore_chunk_by_id(&t,&d,&unknown),Err(IoStoreReadError::ChunkIndexOutOfRange))}
 #[test]fn reads_chunk_across_multiple_blocks(){let t=toc(1,u64::MAX,vec![IoStoreChunkRange{offset:2,length:6}],vec![b(0,4,4),b(4,3,4)]);let d=Mem(vec![b"ABCDxyz".to_vec()]);let x=read_iostore_chunk(&t,&d,0).unwrap();assert_eq!(x.blocks.len(),2);assert_eq!(x.blocks[0].chunk_length,2);assert_eq!(x.blocks[1].chunk_offset,2);assert_eq!(x.compressed_bytes_read,7)}
 #[test]fn reads_across_partition_boundary(){let t=toc(2,4,vec![IoStoreChunkRange{offset:0,length:4}],vec![b(2,4,4)]);let d=Mem(vec![b"abCD".to_vec(),b"EFgh".to_vec()]);assert_eq!(read_iostore_chunk(&t,&d,0).unwrap().blocks[0].compressed,b"CDEF")}
 #[test]fn rejects_missing_and_truncated_partitions(){let t=toc(2,4,vec![IoStoreChunkRange{offset:0,length:4}],vec![b(2,4,4)]);assert_eq!(read_iostore_chunk(&t,&Mem(vec![b"abcd".to_vec()]),0),Err(IoStoreReadError::InvalidPartitionLayout));assert_eq!(read_iostore_chunk(&t,&Mem(vec![b"abcd".to_vec(),b"E".to_vec()]),0),Err(IoStoreReadError::BlockOutsidePartitions))}
 #[test]fn rejects_invalid_index_and_uncovered_range(){let t=toc(1,u64::MAX,vec![IoStoreChunkRange{offset:0,length:8}],vec![b(0,2,4)]);let d=Mem(vec![b"ok".to_vec()]);assert_eq!(read_iostore_chunk(&t,&d,2),Err(IoStoreReadError::ChunkIndexOutOfRange));assert_eq!(read_iostore_chunk(&t,&d,0),Err(IoStoreReadError::BlockOutsidePartitions))}
 #[test]fn rejects_partition_overflow_and_read_cap(){let t=toc(1,4,vec![IoStoreChunkRange{offset:0,length:4}],vec![b(4,4,4)]);assert_eq!(read_iostore_chunk(&t,&Mem(vec![b"abcdefgh".to_vec()]),0),Err(IoStoreReadError::BlockOutsidePartitions));let h=toc(1,u64::MAX,vec![IoStoreChunkRange{offset:0,length:1}],vec![b(0,(MAX_COMPRESSED_CHUNK_READ+1)as u32,1)]);assert_eq!(read_iostore_chunk(&h,&Mem(vec![vec![0;4]]),0),Err(IoStoreReadError::ChunkReadLimitExceeded))}
}