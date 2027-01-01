import sys
import time
import unittest

import qa_client

SERVER = [sys.executable, "-c", "import time; print('{\"event\": \"ready\"}', flush=True); time.sleep(60)"]


class Watch(unittest.TestCase):
    def test_one_server_that_ends_stops_the_other(self):
        begun = time.monotonic()
        with self.assertRaisesRegex(SystemExit, "ended with -9"):
            with qa_client.service(SERVER, None):
                other = qa_client.RUNNING[0]
                with qa_client.service(SERVER, None):
                    qa_client.RUNNING[1].kill()
                    qa_client.watch()
        self.assertIsNotNone(other.poll())
        self.assertEqual(qa_client.RUNNING, [])
        self.assertLess(time.monotonic() - begun, 20)


if __name__ == "__main__":
    unittest.main()
