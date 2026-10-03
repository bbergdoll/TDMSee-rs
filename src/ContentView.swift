//
//  ContentView.swift
//  TDMSee
//
//  Created by Brant Bergdoll on 2/8/26.
//

import SwiftUI

struct ContentView: View {
    @ObservedObject var viewModel: TDMSViewModel

    var body: some View {
        TDMSMainView(viewModel: viewModel)
    }
}

#Preview {
    ContentView(viewModel: TDMSViewModel(reader: TDMSReaderFactory.make()))
}
