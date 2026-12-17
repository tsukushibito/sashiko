use super::*;

fn info(logical: u8, core: u8, class: u8, flags: u32) -> SYSTEM_CPU_SET_INFORMATION {
    SYSTEM_CPU_SET_INFORMATION {
        Size: size_of::<SYSTEM_CPU_SET_INFORMATION>() as u32,
        Type: CpuSetInformation,
        Anonymous: SYSTEM_CPU_SET_INFORMATION_0 {
            CpuSet: SYSTEM_CPU_SET_INFORMATION_0_0 {
                Id: 901 - u32::from(logical),
                LogicalProcessorIndex: logical,
                CoreIndex: core,
                EfficiencyClass: class,
                Anonymous1: SYSTEM_CPU_SET_INFORMATION_0_0_0 {
                    AllFlags: flags as u8,
                },
                ..Default::default()
            },
        },
    }
}

#[test]
fn highest_class_uses_ids_and_counts_distinct_physical_cores() {
    let topology = [
        info(0, 0, 1, 0),
        info(1, 1, 2, 0),
        info(2, 1, 2, 0),
        info(3, 2, 0, 0),
        info(4, 3, 2, 0),
        info(63, 4, 2, 0),
        info(5, 5, 2, SYSTEM_CPU_SET_INFORMATION_PARKED),
        info(6, 6, 2, SYSTEM_CPU_SET_INFORMATION_ALLOCATED),
        info(7, 7, 2, SYSTEM_CPU_SET_INFORMATION_REALTIME),
    ];
    let sets = choose(&topology, u64::MAX).unwrap();
    assert_eq!(sets.ids(), &[838, 897, 899, 900]);
    assert_eq!(sets.cores.logical_mask, 1 << 63 | 0b10110);
    assert_eq!(sets.cores.efficiency_class, 2);
    assert_eq!(sets.cores.physical_cores, 3);
    assert!(choose(&topology[..5], u64::MAX).is_none());
    assert!(choose(&topology, 0xffff).is_none());
}

#[test]
fn never_force_a_homogeneous_or_incomplete_topology() {
    let mut data = [
        info(0, 0, 3, 0),
        info(1, 1, 3, 0),
        info(2, 2, 3, 0),
        info(3, 3, 3, 0),
    ];
    assert!(choose(&data, 15).is_none());
    data[3] = info(3, 3, 2, 0);
    assert!(choose(&data, 15).is_some());
    data[3].Size += 8;
    assert!(choose(&data, 15).is_none());
    data[3] = info(3, 3, 2, 0);
    data[3].Type = -1;
    assert!(choose(&data, 15).is_none());
    data[3] = info(3, 3, 2, 0);
    data[3].Anonymous.CpuSet.Group = 1;
    assert!(choose(&data, 15).is_none());
    data[3] = info(2, 3, 3, 0);
    assert!(choose(&data, 15).is_none());
}
