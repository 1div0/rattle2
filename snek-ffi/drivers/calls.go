package main

import (
	"bytes"
	"courier/go/courier"
	"fmt"
)

func must[T any](v T, err error) T {
	if err != nil {
		panic(err)
	}
	return v
}

func main() {
	request := []byte{0, 255, 17}
	q := courier.NewQueue()
	send := func() {
		if !must(q.Send(courier.Bytes_View(request))) {
			panic("worker unavailable")
		}
	}
	send()
	view := must(must(q.AsRef()).View())
	fmt.Printf("%x\n", must(view.Copy()))
	owned := must(q.Take())
	fmt.Printf("%x\n", must(must(owned.AsRef()).Copy()))
	fmt.Printf("%x\n", must(must(must(q.AsRef()).View()).Copy()))
	owned.Free()

	send()
	view = must(must(q.AsRef()).View())
	if err := view.Read(func(held []byte) {
		if _, err := q.Take(); err != courier.ErrBorrowed {
			panic("moved a borrowed value")
		}
		q.Free()
		if !bytes.Equal(held, request) {
			panic("dropped a live borrow")
		}
	}); err != nil {
		panic(err)
	}
	if _, err := view.Copy(); err != courier.ErrFreed {
		panic("read a stale borrow")
	}
}
