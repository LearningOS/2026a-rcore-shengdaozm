use crate::sync::{Condvar, Mutex, MutexBlocking, MutexSpin, Semaphore};
use crate::task::{block_current_and_run_next, current_process, current_task};
use crate::timer::{add_timer, get_time_ms};
use alloc::{sync::Arc, vec, vec::Vec};

/// Banker's algorithm safety check. Returns true if the state is safe.
fn deadlock_check(
    available: Vec<usize>,
    allocation: Vec<Vec<usize>>,
    need: Vec<Vec<usize>>,
) -> bool {
    let (n, m) = (allocation.len(), allocation[0].len());
    let mut work = available;
    let mut finish = vec![false; n];
    loop {
        let mut idx = usize::MAX;
        for i in 0..n {
            if finish[i] {
                continue;
            }
            if (0..m).all(|j| need[i][j] <= work[j]) {
                idx = i;
                break;
            }
        }
        if idx == usize::MAX {
            break;
        }
        for j in 0..m {
            work[j] += allocation[idx][j];
        }
        finish[idx] = true;
    }
    finish.iter().all(|&x| x)
}
/// sleep syscall
pub fn sys_sleep(ms: usize) -> isize {
    trace!(
        "kernel:pid[{}] tid[{}] sys_sleep",
        current_task().unwrap().process.upgrade().unwrap().getpid(),
        current_task()
            .unwrap()
            .inner_exclusive_access()
            .res
            .as_ref()
            .unwrap()
            .tid
    );
    let expire_ms = get_time_ms() + ms;
    let task = current_task().unwrap();
    add_timer(expire_ms, task);
    block_current_and_run_next();
    0
}
/// mutex create syscall
pub fn sys_mutex_create(blocking: bool) -> isize {
    trace!(
        "kernel:pid[{}] tid[{}] sys_mutex_create",
        current_task().unwrap().process.upgrade().unwrap().getpid(),
        current_task()
            .unwrap()
            .inner_exclusive_access()
            .res
            .as_ref()
            .unwrap()
            .tid
    );
    let process = current_process();
    let mutex: Option<Arc<dyn Mutex>> = if !blocking {
        Some(Arc::new(MutexSpin::new()))
    } else {
        Some(Arc::new(MutexBlocking::new()))
    };
    let mut process_inner = process.inner_exclusive_access();
    if let Some(id) = process_inner
        .mutex_list
        .iter()
        .enumerate()
        .find(|(_, item)| item.is_none())
        .map(|(id, _)| id)
    {
        process_inner.mutex_list[id] = mutex;
        id as isize
    } else {
        process_inner.mutex_list.push(mutex);
        process_inner.mutex_list.len() as isize - 1
    }
}
/// mutex lock syscall
pub fn sys_mutex_lock(mutex_id: usize) -> isize {
    trace!(
        "kernel:pid[{}] tid[{}] sys_mutex_lock",
        current_task().unwrap().process.upgrade().unwrap().getpid(),
        current_task()
            .unwrap()
            .inner_exclusive_access()
            .res
            .as_ref()
            .unwrap()
            .tid
    );
    let process = current_process();
    let task = current_task().unwrap();
    // record the pending request before running the safety check
    task.inner_exclusive_access().mutex_need = mutex_id;
    if process.inner_exclusive_access().dlcheck_option {
        let process_inner = process.inner_exclusive_access();
        let n = process_inner.tasks.len();
        let m = process_inner.mutex_list.len();
        let mut available = vec![1; m];
        let mut allocation = vec![vec![0; m]; n];
        let mut need = vec![vec![0; m]; n];
        for (i, t) in process_inner.tasks.iter().enumerate() {
            if let Some(t) = t {
                let ti = t.inner_exclusive_access();
                for mid in ti.mutex_allocation.iter() {
                    allocation[i][*mid] += 1;
                    available[*mid] -= 1;
                }
                if ti.mutex_need != usize::MAX {
                    need[i][ti.mutex_need] += 1;
                }
            }
        }
        if !deadlock_check(available, allocation, need) {
            task.inner_exclusive_access().mutex_need = usize::MAX;
            return -0xDEAD;
        }
    }
    let mutex = Arc::clone(
        process.inner_exclusive_access().mutex_list[mutex_id]
            .as_ref()
            .unwrap(),
    );
    mutex.lock();
    let mut ti = task.inner_exclusive_access();
    ti.mutex_allocation.push(mutex_id);
    ti.mutex_need = usize::MAX;
    0
}
/// mutex unlock syscall
pub fn sys_mutex_unlock(mutex_id: usize) -> isize {
    trace!(
        "kernel:pid[{}] tid[{}] sys_mutex_unlock",
        current_task().unwrap().process.upgrade().unwrap().getpid(),
        current_task()
            .unwrap()
            .inner_exclusive_access()
            .res
            .as_ref()
            .unwrap()
            .tid
    );
    let process = current_process();
    let task = current_task().unwrap();
    let mutex = Arc::clone(
        process.inner_exclusive_access().mutex_list[mutex_id]
            .as_ref()
            .unwrap(),
    );
    let mut ti = task.inner_exclusive_access();
    if let Some(idx) = ti.mutex_allocation.iter().position(|id| *id == mutex_id) {
        ti.mutex_allocation.remove(idx);
    }
    ti.mutex_need = usize::MAX;
    drop(ti);
    mutex.unlock();
    0
}
/// semaphore create syscall
pub fn sys_semaphore_create(res_count: usize) -> isize {
    trace!(
        "kernel:pid[{}] tid[{}] sys_semaphore_create",
        current_task().unwrap().process.upgrade().unwrap().getpid(),
        current_task()
            .unwrap()
            .inner_exclusive_access()
            .res
            .as_ref()
            .unwrap()
            .tid
    );
    let process = current_process();
    let mut process_inner = process.inner_exclusive_access();
    let id = if let Some(id) = process_inner
        .semaphore_list
        .iter()
        .enumerate()
        .find(|(_, item)| item.is_none())
        .map(|(id, _)| id)
    {
        process_inner.semaphore_list[id] = Some(Arc::new(Semaphore::new(res_count, id)));
        id
    } else {
        let new_id = process_inner.semaphore_list.len();
        process_inner
            .semaphore_list
            .push(Some(Arc::new(Semaphore::new(res_count, new_id))));
        new_id
    };
    id as isize
}
/// semaphore up syscall
pub fn sys_semaphore_up(sem_id: usize) -> isize {
    trace!(
        "kernel:pid[{}] tid[{}] sys_semaphore_up",
        current_task().unwrap().process.upgrade().unwrap().getpid(),
        current_task()
            .unwrap()
            .inner_exclusive_access()
            .res
            .as_ref()
            .unwrap()
            .tid
    );
    let process = current_process();
    let task = current_task().unwrap();
    let sem = Arc::clone(
        process.inner_exclusive_access().semaphore_list[sem_id]
            .as_ref()
            .unwrap(),
    );
    // release one instance held by the caller, if any
    let mut ti = task.inner_exclusive_access();
    if let Some(idx) = ti.sem_allocation.iter().position(|(id, _)| *id == sem_id) {
        ti.sem_allocation[idx].1 -= 1;
        if ti.sem_allocation[idx].1 == 0 {
            ti.sem_allocation.remove(idx);
        }
    }
    drop(ti);
    sem.up();
    0
}
/// semaphore down syscall
pub fn sys_semaphore_down(sem_id: usize) -> isize {
    trace!(
        "kernel:pid[{}] tid[{}] sys_semaphore_down",
        current_task().unwrap().process.upgrade().unwrap().getpid(),
        current_task()
            .unwrap()
            .inner_exclusive_access()
            .res
            .as_ref()
            .unwrap()
            .tid
    );
    let process = current_process();
    let task = current_task().unwrap();
    task.inner_exclusive_access().sem_need = sem_id;
    if process.inner_exclusive_access().dlcheck_option {
        let process_inner = process.inner_exclusive_access();
        let n = process_inner.tasks.len();
        let m = process_inner.semaphore_list.len();
        let mut available = vec![0; m];
        for (j, sem) in process_inner.semaphore_list.iter().enumerate() {
            if let Some(sem) = sem {
                available[j] = sem.inner.exclusive_access().count.max(0) as usize;
            }
        }
        let mut allocation = vec![vec![0; m]; n];
        let mut need = vec![vec![0; m]; n];
        for (i, t) in process_inner.tasks.iter().enumerate() {
            if let Some(t) = t {
                let ti = t.inner_exclusive_access();
                for (sid, cnt) in ti.sem_allocation.iter() {
                    allocation[i][*sid] += *cnt;
                }
                if ti.sem_need != usize::MAX {
                    need[i][ti.sem_need] += 1;
                }
            }
        }
        if !deadlock_check(available, allocation, need) {
            task.inner_exclusive_access().sem_need = usize::MAX;
            return -0xDEAD;
        }
    }
    let sem = Arc::clone(
        process.inner_exclusive_access().semaphore_list[sem_id]
            .as_ref()
            .unwrap(),
    );
    sem.down();
    // If we were woken by `up`, it has already recorded our acquisition and
    // cleared sem_need; otherwise we acquired the instance right away.
    let mut ti = task.inner_exclusive_access();
    if ti.sem_need == sem_id {
        if let Some((_, cnt)) = ti.sem_allocation.iter_mut().find(|(id, _)| *id == sem_id) {
            *cnt += 1;
        } else {
            ti.sem_allocation.push((sem_id, 1));
        }
        ti.sem_need = usize::MAX;
    }
    0
}
/// condvar create syscall
pub fn sys_condvar_create() -> isize {
    trace!(
        "kernel:pid[{}] tid[{}] sys_condvar_create",
        current_task().unwrap().process.upgrade().unwrap().getpid(),
        current_task()
            .unwrap()
            .inner_exclusive_access()
            .res
            .as_ref()
            .unwrap()
            .tid
    );
    let process = current_process();
    let mut process_inner = process.inner_exclusive_access();
    let id = if let Some(id) = process_inner
        .condvar_list
        .iter()
        .enumerate()
        .find(|(_, item)| item.is_none())
        .map(|(id, _)| id)
    {
        process_inner.condvar_list[id] = Some(Arc::new(Condvar::new()));
        id
    } else {
        process_inner
            .condvar_list
            .push(Some(Arc::new(Condvar::new())));
        process_inner.condvar_list.len() - 1
    };
    id as isize
}
/// condvar signal syscall
pub fn sys_condvar_signal(condvar_id: usize) -> isize {
    trace!(
        "kernel:pid[{}] tid[{}] sys_condvar_signal",
        current_task().unwrap().process.upgrade().unwrap().getpid(),
        current_task()
            .unwrap()
            .inner_exclusive_access()
            .res
            .as_ref()
            .unwrap()
            .tid
    );
    let process = current_process();
    let process_inner = process.inner_exclusive_access();
    let condvar = Arc::clone(process_inner.condvar_list[condvar_id].as_ref().unwrap());
    drop(process_inner);
    condvar.signal();
    0
}
/// condvar wait syscall
pub fn sys_condvar_wait(condvar_id: usize, mutex_id: usize) -> isize {
    trace!(
        "kernel:pid[{}] tid[{}] sys_condvar_wait",
        current_task().unwrap().process.upgrade().unwrap().getpid(),
        current_task()
            .unwrap()
            .inner_exclusive_access()
            .res
            .as_ref()
            .unwrap()
            .tid
    );
    let process = current_process();
    let process_inner = process.inner_exclusive_access();
    let condvar = Arc::clone(process_inner.condvar_list[condvar_id].as_ref().unwrap());
    let mutex = Arc::clone(process_inner.mutex_list[mutex_id].as_ref().unwrap());
    drop(process_inner);
    condvar.wait(mutex);
    0
}
/// enable deadlock detection syscall
pub fn sys_enable_deadlock_detect(enabled: usize) -> isize {
    trace!("kernel: sys_enable_deadlock_detect");
    let process = current_process();
    let mut inner = process.inner_exclusive_access();
    match enabled {
        0 => {
            inner.dlcheck_option = false;
            0
        }
        1 => {
            inner.dlcheck_option = true;
            0
        }
        _ => -1,
    }
}
