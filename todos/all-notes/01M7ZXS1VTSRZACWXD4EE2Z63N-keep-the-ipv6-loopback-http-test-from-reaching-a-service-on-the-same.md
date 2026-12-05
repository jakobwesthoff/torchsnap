---
title: "Keep the IPv6-loopback HTTP test from reaching a service on the same IPv4 port"
kind: bug
component: gadget-host
origin: implementation
tags: [gpui-rewrite]
---
# Keep the IPv6-loopback HTTP test from reaching a service on the same IPv4 port

`caps::http::tests::a_listed_localhost_reaches_a_service_on_ipv6_loopback_only` in `crates/torchsnap-core/src/caps/http.rs` failed once in a full check on 2026-11-21 with status 426 where it expects 200, and passed when run alone twice.

## Problem

The test binds a listener to `[::1]:0` and asks for `http://localhost:<port>/`. The client tries `127.0.0.1:<port>` before `::1`. When some other process on the machine happens to listen on the same port number on IPv4 loopback, that process answers first, here with 426, and the test fails. Read in the code, not reproduced on purpose; the 426 fits no part of the test's own server, which answers 200.

## Suggested fix

Bind the IPv4 loopback port with the same number as well (or pick a port free on both families first and keep an IPv4 listener on it that refuses connections), so `127.0.0.1:<port>` can never reach a foreign service while the test runs. Repeat the test under load before calling it fixed.
