//! Bounded x64 control-flow validation.
//!
//! This is a conservative linear-sweep analysis of a supplied executable byte
//! range. It does not discover code hidden behind jump tables or prove that
//! every byte in a PE section is code. It validates direct branch targets
//! against decoded instruction boundaries and reports unresolved exits.

use iced_x86::{Decoder, DecoderOptions, FlowControl};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstructionSpan {
    pub ip: u64,
    pub next_ip: u64,
    pub flow: FlowControl,
    pub direct_target: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlFlowIssueKind {
    InvalidInstruction,
    BranchIntoInstruction,
    ExternalDirectTarget,
    IndirectCall,
    IndirectBranch,
    FallsThroughRange,
    UnsupportedControlFlow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControlFlowIssue {
    pub source_ip: u64,
    pub target_ip: Option<u64>,
    pub kind: ControlFlowIssueKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlFlowReport {
    pub range_start: u64,
    pub range_end: u64,
    pub instructions: Vec<InstructionSpan>,
    pub instruction_boundaries: BTreeSet<u64>,
    pub issues: Vec<ControlFlowIssue>,
    pub direct_internal_edges: usize,
    pub direct_external_edges: usize,
    pub indirect_edges: usize,
    pub is_closed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlFlowError {
    EmptyRange,
    AddressRangeOverflow,
}

fn is_terminator(flow: FlowControl) -> bool {
    matches!(
        flow,
        FlowControl::UnconditionalBranch
            | FlowControl::IndirectBranch
            | FlowControl::Return
            | FlowControl::Interrupt
            | FlowControl::Exception
    )
}

/// Analyze one bounded x64 byte range and report unresolved control-flow
/// edges. A closed result is not proof that jump tables or hidden code paths
/// do not exist elsewhere in the PE image.
pub fn analyze_bounded_control_flow(
    bytes: &[u8],
    ip: u64,
) -> Result<ControlFlowReport, ControlFlowError> {
    if bytes.is_empty() {
        return Err(ControlFlowError::EmptyRange);
    }
    let range_end = ip
        .checked_add(bytes.len() as u64)
        .ok_or(ControlFlowError::AddressRangeOverflow)?;
    let mut decoder = Decoder::with_ip(64, bytes, ip, DecoderOptions::NONE);
    let mut instructions = Vec::new();
    let mut boundaries = BTreeSet::new();
    let mut issues = Vec::new();
    let mut direct_internal_edges = 0usize;
    let mut direct_external_edges = 0usize;
    let mut indirect_edges = 0usize;

    while decoder.can_decode() {
        let ins = decoder.decode();
        let source_ip = ins.ip();
        let next_ip = ins.next_ip();
        boundaries.insert(source_ip);
        if ins.is_invalid() {
            issues.push(ControlFlowIssue {
                source_ip,
                target_ip: None,
                kind: ControlFlowIssueKind::InvalidInstruction,
            });
            continue;
        }

        let flow = ins.flow_control();
        let direct_target = match flow {
            FlowControl::Call
            | FlowControl::ConditionalBranch
            | FlowControl::UnconditionalBranch
            | FlowControl::XbeginXabortXend => Some(ins.near_branch_target()),
            _ => None,
        };

        match flow {
            FlowControl::IndirectCall => {
                indirect_edges += 1;
                issues.push(ControlFlowIssue {
                    source_ip,
                    target_ip: None,
                    kind: ControlFlowIssueKind::IndirectCall,
                });
            }
            FlowControl::IndirectBranch => {
                indirect_edges += 1;
                issues.push(ControlFlowIssue {
                    source_ip,
                    target_ip: None,
                    kind: ControlFlowIssueKind::IndirectBranch,
                });
            }
            FlowControl::XbeginXabortXend => {
                issues.push(ControlFlowIssue {
                    source_ip,
                    target_ip: direct_target,
                    kind: ControlFlowIssueKind::UnsupportedControlFlow,
                });
            }
            _ => {}
        }

        if let Some(target) = direct_target {
            if target >= ip && target < range_end {
                direct_internal_edges += 1;
            } else {
                direct_external_edges += 1;
                issues.push(ControlFlowIssue {
                    source_ip,
                    target_ip: Some(target),
                    kind: ControlFlowIssueKind::ExternalDirectTarget,
                });
            }
        }

        instructions.push(InstructionSpan {
            ip: source_ip,
            next_ip,
            flow,
            direct_target,
        });
    }

    for ins in &instructions {
        if let Some(target) = ins.direct_target {
            if target >= ip && target < range_end && !boundaries.contains(&target) {
                issues.push(ControlFlowIssue {
                    source_ip: ins.ip,
                    target_ip: Some(target),
                    kind: ControlFlowIssueKind::BranchIntoInstruction,
                });
            }
        }
    }

    if let Some(last) = instructions.last() {
        if last.next_ip == range_end && !is_terminator(last.flow) {
            issues.push(ControlFlowIssue {
                source_ip: last.ip,
                target_ip: Some(range_end),
                kind: ControlFlowIssueKind::FallsThroughRange,
            });
        }
    }
    let is_closed = issues.is_empty();
    Ok(ControlFlowReport {
        range_start: ip,
        range_end,
        instructions,
        instruction_boundaries: boundaries,
        issues,
        direct_internal_edges,
        direct_external_edges,
        indirect_edges,
        is_closed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_closed_internal_loop() {
        let report = analyze_bounded_control_flow(&[0xeb, 0xfe], 0x1000).unwrap();
        assert!(report.is_closed);
        assert_eq!(report.direct_internal_edges, 1);
        assert_eq!(report.direct_external_edges, 0);
    }

    #[test]
    fn rejects_conditional_branch_that_falls_out_of_range() {
        let report = analyze_bounded_control_flow(&[0x74, 0x00], 0x1000).unwrap();
        assert!(!report.is_closed);
        assert!(report
            .issues
            .iter()
            .any(|i| { i.kind == ControlFlowIssueKind::FallsThroughRange }));
    }

    #[test]
    fn rejects_direct_branch_into_middle_of_instruction() {
        let report =
            analyze_bounded_control_flow(&[0xeb, 0x01, 0x48, 0x89, 0xd8, 0xc3], 0x2000).unwrap();
        assert!(!report.is_closed);
        assert!(report
            .issues
            .iter()
            .any(|i| { i.kind == ControlFlowIssueKind::BranchIntoInstruction }));
    }

    #[test]
    fn reports_external_direct_edges_and_indirect_edges() {
        let external =
            analyze_bounded_control_flow(&[0xe8, 0xfb, 0x0f, 0, 0, 0xc3], 0x1000).unwrap();
        assert_eq!(external.direct_external_edges, 1);
        assert!(external
            .issues
            .iter()
            .any(|i| { i.kind == ControlFlowIssueKind::ExternalDirectTarget }));

        let indirect = analyze_bounded_control_flow(&[0xff, 0xe0], 0x3000).unwrap();
        assert_eq!(indirect.indirect_edges, 1);
        assert!(indirect
            .issues
            .iter()
            .any(|i| { i.kind == ControlFlowIssueKind::IndirectBranch }));
    }

    #[test]
    fn reports_invalid_bytes_and_range_overflow() {
        let invalid = analyze_bounded_control_flow(&[0x0f, 0xff], 0x4000).unwrap();
        assert!(!invalid.is_closed);
        assert!(invalid
            .issues
            .iter()
            .any(|i| { i.kind == ControlFlowIssueKind::InvalidInstruction }));
        assert_eq!(
            analyze_bounded_control_flow(&[0x90], u64::MAX),
            Err(ControlFlowError::AddressRangeOverflow)
        );
    }

    #[test]
    fn rejects_empty_ranges_instead_of_marking_them_closed() {
        assert_eq!(
            analyze_bounded_control_flow(&[], 0x1000),
            Err(ControlFlowError::EmptyRange)
        );
    }

    #[test]
    fn accepts_return_terminated_sequence() {
        let report = analyze_bounded_control_flow(&[0x90, 0xc3], 0x5000).unwrap();
        assert!(report.is_closed);
        assert_eq!(report.instructions.len(), 2);
    }
}
