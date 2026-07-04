import unittest

import pytest


def check_total(order, expected):
    for item in order:
        assert item["price"] >= 0
    assert sum(item["price"] for item in order) == expected


def test_uses_helper_with_loop_assertion():
    order = [{"price": 10}, {"price": 20}]
    check_total(order, 30)


def test_has_two_assertions():
    total = 100 - 15
    assert total == 85


@pytest.mark.skip(reason="agent deferred while debugging")
def test_not_skipped_yet():
    assert 2 + 2 == 4


class LegacyCheckoutTests(unittest.TestCase):
    def test_unittest_style_weakened_later(self):
        result = 1 + 1 == 2
        self.assertTrue(result)
