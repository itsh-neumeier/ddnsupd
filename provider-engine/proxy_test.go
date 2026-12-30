package main

import (
	"context"
	"encoding/json"
	"net/http"
	"testing"
)

func TestDynDNSHetzner(t *testing.T) {
	for _, scenario := range []struct {
		name, typ, value, initial, code string
		missing, multiple               bool
		writes                          int
	}{
		{name: "IPv4 change", typ: "A", value: "8.8.8.8", initial: "1.1.1.1", writes: 1},
		{name: "unchanged", typ: "A", value: "8.8.8.8", initial: "8.8.8.8"},
		{name: "IPv6 canonical", typ: "AAAA", value: "2606:4700:4700:0:0:0:0:1111", initial: "2606:4700:4700::1111"},
		{name: "create missing", typ: "A", value: "8.8.8.8", missing: true, writes: 1},
		{name: "ambiguous siblings", typ: "A", value: "8.8.8.8", initial: "1.1.1.1", multiple: true, code: "conflict"},
		{name: "private rejected", typ: "A", value: "192.168.10.1", code: "invalid_input"},
		{name: "TXT unsupported", typ: "TXT", value: "challenge", code: "invalid_input"},
	} {
		t.Run(scenario.name, func(t *testing.T) {
			state := scenario.initial
			missing := scenario.missing
			writes := 0
			client := &http.Client{Transport: transportFunc(func(r *http.Request) (*http.Response, error) {
				if r.URL.Host != "api.hetzner.cloud" {
					t.Fatal("unexpected host")
				}
				if r.Method == "GET" && r.URL.Path == "/v1/zones/123" {
					return response(`{"zone":{"name":"example.org","mode":"primary"}}`), nil
				}
				if r.Method == "GET" && r.URL.Path == "/v1/zones/123/rrsets/home/"+scenario.typ {
					if missing {
						out := response(`{}`)
						out.StatusCode = 404
						return out, nil
					}
					records := []map[string]string{{"value": state}}
					if scenario.multiple {
						records = append(records, map[string]string{"value": "9.9.9.9", "comment": "preserve"})
					}
					body, _ := json.Marshal(map[string]any{"rrset": map[string]any{"records": records}})
					return response(string(body)), nil
				}
				if r.Method == "POST" && (r.URL.Path == "/v1/zones/123/rrsets" || r.URL.Path == "/v1/zones/123/rrsets/home/"+scenario.typ+"/actions/set_records") {
					var body struct{ Records []struct{ Value string } }
					if json.NewDecoder(r.Body).Decode(&body) != nil || len(body.Records) != 1 {
						t.Fatal("invalid write")
					}
					writes++
					state = body.Records[0].Value
					missing = false
					return response(`{"action":{"status":"success"}}`), nil
				}
				t.Fatalf("unexpected %s %s", r.Method, r.URL.Path)
				return nil, nil
			})}
			result, err := proxyUpdate(context.Background(), client, ProxyRequest{Token: "fixture", ZoneID: "123", ZoneName: "example.org", Name: "home", Type: scenario.typ, Value: scenario.value})
			code := ""
			if err != nil {
				code = errorCode(err).Code
			}
			if code != scenario.code || writes != scenario.writes || (err == nil && !result.Verified) {
				t.Fatalf("result=%+v code=%s writes=%d", result, code, writes)
			}
		})
	}
}
