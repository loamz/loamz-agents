#!/bin/sh
# In a container with its own cgroup tree: cgroup v2 lets a group hand its controllers to children only when it holds no process of
# its own, so everything here moves one level down first. Then the sandboxes get groups beside it, with real limits.
set -eu
mkdir -p /sys/fs/cgroup/service
for pid in $(cat /sys/fs/cgroup/cgroup.procs); do
  echo "$pid" >/sys/fs/cgroup/service/cgroup.procs 2>/dev/null || true
done
echo "+cpu +memory +pids" >/sys/fs/cgroup/cgroup.subtree_control
exec unshare -m --propagation private /usr/local/bin/loamz-sandbox
