import importlib.util
import pathlib
import unittest
spec=importlib.util.spec_from_file_location("audit",pathlib.Path(__file__).resolve().parents[1]/"tools/linux_adversarial.py")
audit=importlib.util.module_from_spec(spec);spec.loader.exec_module(audit)
class TraceClassifier(unittest.TestCase):
    def test_only_private_spawn_pair(self):
        lines=['4140  socketpair(AF_UNIX, SOCK_SEQPACKET|SOCK_CLOEXEC, 0, [9, 10]) = 0',
               '4140  recvfrom(9, "", 8, 0, NULL, NULL) = 0',
               '4140  close(9) = 0']
        ipc,bad=audit.classify_network(lines)
        self.assertEqual(len(ipc),2);self.assertEqual(bad,[])
        for line in ['4141  recvfrom(9, "", 8, 0, NULL, NULL) = 0',
                     '4140  recvfrom(9, "", 8, 0, NULL, NULL) = 0',
                     '4140  socket(AF_INET, SOCK_STREAM, IPPROTO_IP) = -1 EPERM (Operation not permitted)',
                     '4140  connect(8, {sa_family=AF_UNIX}, 16) = -1 EACCES (Permission denied)',
                     '4140  sendto(8, "x", 1, 0, NULL, 0) = 1',
                     '4140  socket(AF_INET, SOCK_STREAM <unfinished ...>']:
            self.assertEqual(audit.classify_network(lines+[line])[1],[line])
    def test_replaced_descriptor_not_exempt(self):
        lines=['2 socketpair(AF_UNIX, SOCK_SEQPACKET|SOCK_CLOEXEC, 0, [9, 10]) = 0',
               '2 dup2(7, 9) = 9','2 recvfrom(9, "", 8, 0, NULL, NULL) = 0']
        self.assertEqual(audit.classify_network(lines)[1],[lines[-1]])
if __name__=="__main__":unittest.main()
