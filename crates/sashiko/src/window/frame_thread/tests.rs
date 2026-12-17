use super::*;
use FrameThreadPolicy::*;

fn snapshot() -> (Option<(u32, u32)>, Vec<u32>) {
    let power = thread_power()
        .ok()
        .map(|s| (s.ControlMask, s.StateMask & s.ControlMask));
    let ids = cpu_sets::selected(&mut [0; 64]).unwrap().to_vec();
    (power, ids)
}

#[test]
fn switch_release_and_drop_on_a_private_thread() {
    std::thread::spawn(|| {
        let original = snapshot();
        for target in [HighQos, CpuSets] {
            let mut thread = FrameThread::default();
            assert_eq!(thread.set(System).unwrap(), FrameThreadStatus::default());
            for mode in [HighQos, CpuSets, System, target] {
                let status = thread.set(mode).unwrap();
                let state = snapshot();
                assert_eq!(status.requested, mode);
                assert_eq!(thread.set(mode).unwrap(), status);
                eprintln!("{status:?} {state:?}");
                match status.applied {
                    System => {
                        assert_eq!(state, original);
                        assert_eq!(status.fallback.is_some(), mode != System);
                    }
                    HighQos => {
                        assert_eq!(mode, HighQos);
                        assert_eq!(state.0, Some((THREAD_POWER_THROTTLING_EXECUTION_SPEED, 0)));
                        assert_eq!(state.1, original.1);
                    }
                    CpuSets => {
                        assert_eq!(mode, CpuSets);
                        assert_eq!(state.0, original.0);
                        let cores = status.cores.unwrap();
                        assert!(cores.physical_cores >= 3);
                        assert_eq!(state.1.len(), cores.logical_mask.count_ones() as usize);
                    }
                }
                if status.applied != System {
                    let nested = FrameThread::default().set(mode).unwrap();
                    assert_eq!(nested.applied, System);
                    assert_eq!(nested.fallback, Some(EXTERNAL));
                    assert_eq!(snapshot(), state);
                }
            }
            drop(thread);
            assert_eq!(snapshot(), original);
        }
    })
    .join()
    .unwrap();
}

#[test]
fn externally_changed_thread_policy_survives_drop() {
    std::thread::spawn(|| {
        let mut thread = FrameThread::default();
        if thread.set(HighQos).unwrap().applied == HighQos {
            // Another owner chooses EcoQoS after we requested HighQoS.
            let eco = THREAD_POWER_THROTTLING_STATE {
                Version: THREAD_POWER_THROTTLING_CURRENT_VERSION,
                ControlMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
                StateMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
            };
            // SAFETY: the local state matches the class and size. This
            // private thread terminates at the end of the test.
            let ok = unsafe {
                SetThreadInformation(
                    GetCurrentThread(),
                    ThreadPowerThrottling,
                    (&raw const eco).cast(),
                    size_of_val(&eco) as u32,
                )
            };
            assert_ne!(ok, 0);
            drop(thread);
            let now = thread_power().unwrap();
            assert_eq!(
                (now.ControlMask, now.StateMask),
                (eco.ControlMask, eco.StateMask)
            );
            set_power(0).unwrap();
        }
        let mut thread = FrameThread::default();
        if thread.set(CpuSets).unwrap().applied == CpuSets {
            let id = cpu_sets::selected(&mut [0; 64]).unwrap()[0];
            // SAFETY: this ID came from the live, private test thread's own
            // selection. Its one-element array remains valid during the call.
            let ok = unsafe { SetThreadSelectedCpuSets(GetCurrentThread(), &id, 1) };
            assert_ne!(ok, 0);
            drop(thread);
            assert_eq!(cpu_sets::selected(&mut [0; 64]).unwrap(), &[id]);
        }
    })
    .join()
    .unwrap();
}
